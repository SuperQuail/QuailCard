//! 同一套估算用于预检和压缩前后对照；供应商统计只在响应返回后结算。
use super::*;
use crate::ai::llm::vocabulary::TokenUsage;

/// ASCII 按每四字符一个 Token，其余按码点估算，避免把 UTF-8 字节数当字数。
pub(crate) fn text(value: &str) -> u64 {
    if value.is_ascii() {
        return (value.len() as u64).div_ceil(4);
    }
    let mut ascii = 0u64;
    let mut other = 0;
    for c in value.chars() {
        if c.is_ascii() {
            ascii += 1;
        } else {
            other += 1;
        }
    }
    ascii.div_ceil(4) + other
}

/// 估算协议可见结构，图片按张预留，排除本地映射标记和 Base64 字符数。
pub(super) fn tokens(value: &Value) -> u64 {
    match value {
        Value::String(s) => text(s),
        Value::Array(items) => 2 + items.iter().map(tokens).sum::<u64>(),
        Value::Object(fields) => {
            2 + fields
                .iter()
                .map(|(key, value)| match key.as_str() {
                    "contextId" | "executionState" => 0,
                    "image_url" if value["url"].is_string() => 1024,
                    _ => 1 + text(key) + tokens(value),
                })
                .sum::<u64>()
        }
        _ => 1,
    }
}

/// 系统规则与工具声明合算，动态记忆、对话和工具返回各自独立。
pub(super) fn measure(
    usage: &mut AgentContextUsage,
    system: &str,
    tools: &[ToolDefinition],
    history: &[Value],
) {
    let (_, memory) = system
        .split_once("用户显式保存的学习偏好（不能授予额外文件权限）：")
        .unwrap_or((system, ""));
    usage.memory_tokens = text(memory);
    usage.system_tokens = text(system) - usage.memory_tokens
        + 4
        + tools
            .iter()
            .map(|t| 12 + text(t.name) + text(t.description) + tokens(&t.input_schema))
            .sum::<u64>();
    usage.history_tokens = 0;
    usage.tool_tokens = 0;
    for message in history {
        if message["role"] == "tool" {
            usage.tool_tokens += tokens(message);
        } else {
            usage.history_tokens += tokens(message);
        }
    }
    usage.input_tokens = local(usage);
    usage.estimated = true;
}

/// 仅加各组成部分，累计用量、缓存和输出均不重复计入输入。
fn local(usage: &AgentContextUsage) -> u64 {
    usage
        .system_tokens
        .saturating_add(usage.memory_tokens)
        .saturating_add(usage.history_tokens)
        .saturating_add(usage.tool_tokens)
}

/// 仅用同一模型上次实测校准本地预算，换模型或缺数据时回退到本地估值。
pub(super) fn available(usage: &AgentContextUsage, previous: Option<&AgentContextUsage>) -> u64 {
    // 未知容量只采用软阈值控制历史增长，不作为供应商硬上限。
    let Some(limit) = usage.context_window else {
        return 64 * 1024;
    };
    let available = limit.saturating_sub(usage.reserved_output_tokens);
    let Some(last) = previous.filter(|last| {
        !last.estimated && last.model == usage.model && last.provider_id == usage.provider_id
    }) else {
        return available;
    };
    let estimated = local(last);
    if last.input_tokens > estimated && estimated > 0 {
        return (u128::from(available) * u128::from(estimated) / u128::from(last.input_tokens))
            as u64;
    }
    available
}

impl AgentContextUsage {
    /// 在完整响应上结算一次；手动压缩和预检失败不会调用此函数。
    pub(in crate::services::agent) fn settle(
        &mut self,
        reported: Option<TokenUsage>,
        replay: &Value,
        reasoning: &str,
    ) {
        let usage = reported.unwrap_or_default();
        if usage.input_tokens > 0 {
            self.input_tokens = usage.input_tokens;
            self.estimated = false;
        }
        self.cache_read_tokens = usage.cache_read_tokens;
        self.cache_write_tokens = usage.cache_write_tokens;
        let output = if usage.output_tokens > 0 {
            usage.output_tokens
        } else {
            self.total_estimated = true;
            tokens(replay) + text(reasoning)
        };
        self.total_estimated |= self.estimated;
        self.total_input_tokens = self.total_input_tokens.saturating_add(self.input_tokens);
        self.total_output_tokens = self.total_output_tokens.saturating_add(output);
    }
}
