//! 只拦截连续、相同、确定性的校验失败。调用次数不限制整段对话。
use crate::{ai::ToolDefinition, error::CommandError, services::agent_ports::AgentCall};
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(in crate::services::agent) struct ValidationGuard {
    last: Option<([u8; 32], [u8; 32])>,
    repeated: bool,
    skip_once: Option<String>,
}

/// 只保留标准化 JSON 的指纹，避免为重试检测再复制一份正文。
fn fingerprint(call: &AgentCall) -> [u8; 32] {
    Sha256::new()
        .chain_update(call.name.as_bytes())
        .chain_update([0])
        .chain_update(call.arguments.to_string().as_bytes())
        .finalize()
        .into()
}

impl ValidationGuard {
    /// 进展或其他动作可改变执行条件。同一轮内修正参数始终允许执行。
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// 连续两次得到了同一校验原因时，后续相同请求只发反馈，避免重复产生副作用。
    pub(super) fn blocks(&self, call: &AgentCall) -> bool {
        self.repeated && self.last.is_some_and(|(key, _)| key == fingerprint(call))
    }

    /// 网络、并发冲突、等待和取消不加入拦截；只比较稳定校验错误及原因。
    pub(super) fn record(&mut self, call: &AgentCall, error: Option<&CommandError>) {
        let Some(error) = error else {
            self.clear();
            return;
        };
        if error.code == "TOOL_REPEAT_BLOCKED" {
            self.skip_once = Some(call.name.clone());
            return;
        }
        if !matches!(
            error.code,
            "VALIDATION_ERROR"
                | "LEARNING_EMPTY_CONTENT"
                | "LEARNING_INVALID_FIELD"
                | "LEARNING_SOURCE_MISSING"
                | "LEARNING_REQUEST_MISMATCH"
                | "LEARNING_RECORD_PROTECTED"
                | "LEARNING_DISABLED"
        ) {
            self.clear();
            return;
        }
        let reason = Sha256::new()
            .chain_update(error.code.as_bytes())
            .chain_update(error.message.as_bytes())
            .finalize()
            .into();
        let current = (fingerprint(call), reason);
        self.repeated = self.last == Some(current);
        self.last = Some(current);
        self.skip_once = None;
    }

    /// 拦截后下一步先让模型处理错误或使用其他工具，随后恢复声明。
    pub(super) fn filter_next(&mut self, definitions: &mut Vec<ToolDefinition>) {
        if let Some(name) = self.skip_once.take() {
            definitions.retain(|d| d.name != name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    /// 改主题、改变错误原因、成功和网络故障都不能命中连续校验拒绝。
    fn corrected_calls_still_run() {
        let mut guard = ValidationGuard::default();
        let mut call = AgentCall {
            id: "a".into(),
            name: "record_learning_progress".into(),
            arguments: json!({"topic":"Java"}),
        };
        let error = CommandError::new("LEARNING_EMPTY_CONTENT", "缺少观察");
        guard.record(&call, Some(&error));
        assert!(!guard.blocks(&call));
        guard.record(
            &call,
            Some(&CommandError::new("LEARNING_EMPTY_CONTENT", "另一原因")),
        );
        assert!(!guard.blocks(&call));
        guard.record(&call, Some(&error));
        call.id = "b".into();
        guard.record(&call, Some(&error));
        assert!(guard.blocks(&call));
        call.arguments["topic"] = json!("Java 语言");
        assert!(!guard.blocks(&call));
        guard.record(&call, None);
        for _ in 0..4 {
            guard.record(&call, Some(&CommandError::new("TTS_TIMEOUT", "超时")));
        }
        assert!(!guard.blocks(&call));
    }
}
