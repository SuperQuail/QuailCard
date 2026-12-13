//! 桌面面板、内置 Agent 和 MCP 的卡片操作都走同一存储端口。
use crate::{
    error::CommandError,
    services::agent_ports::{AgentCards, AgentFuture},
    storage::Storage,
    vaultfs::documents::DocumentKind,
};
use serde_json::{json, Value};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

pub(crate) struct CardsAdapter {
    pub app: tauri::AppHandle,
}

impl CardsAdapter {
    /// 预览和查询不触发刷新。跨文档移动时，来源和目的文档分别通知。
    pub(crate) fn execute(
        &self,
        name: &str,
        args: &Value,
        scope: &[String],
    ) -> Result<Value, CommandError> {
        let result = self.app.state::<Storage>().card_tool(name, args, scope)?;
        if result["applied"] == true {
            for path in result["paths"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let kind = if DocumentKind::of_path(path) == Some(DocumentKind::Markdown) {
                    "card"
                } else {
                    "note"
                };
                crate::mcp_bridge::emit_vault_changed(&self.app, kind, Some(path.to_owned()));
            }
        }
        Ok(result)
    }

    /// 工具请求里的布尔值仅表达删除意图。预览真实操作后等待用户确认，拒绝或关闭均不落盘。
    async fn confirm(&self, preview: &Value, permanent: bool) -> Result<(), CommandError> {
        let action = if permanent {
            "永久删除"
        } else {
            "移入回收站"
        };
        let deleted = preview["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| matches!(row["action"].as_str(), Some("delete" | "permanent")))
            .collect::<Vec<_>>();
        let count = deleted.len();
        let titles = deleted
            .iter()
            .take(5)
            .filter_map(|row| row["title"].as_str())
            .map(|title| {
                format!(
                    "• {}",
                    title.split_whitespace().collect::<Vec<_>>().join(" ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let detail = if permanent {
            "同时清除这些卡片的复习记录，无法撤销。"
        } else {
            "卡片和复习记录可以恢复。"
        };
        let path = preview["path"].as_str().unwrap_or_default();
        let message = format!("将「{path}」中的 {count} 张卡片{action}。{detail}\n本次共涉及 {} 项卡片变更。\n{titles}{}", preview["changes"].as_array().map_or(0,Vec::len), if count > 5 { "\n…仅列出前 5 张" } else { "" });
        let (send, receive) = tokio::sync::oneshot::channel();
        self.app
            .dialog()
            .message(message)
            .title("确认卡片操作")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                action.into(),
                "取消".into(),
            ))
            .show(move |approved| {
                let _ = send.send(approved);
            });
        if receive.await != Ok(true) {
            return Err(CommandError::new(
                "CARD_DELETE_CANCELLED",
                "已取消删除，未修改卡片",
            ));
        }
        Ok(())
    }
}

impl AgentCards for CardsAdapter {
    /// 与预览使用相同的资料范围和整篇版本，评分不影响文档编辑证据。
    fn matches_revision(&self, path: &str, revision: u64, scope: &[String]) -> bool {
        let query = json!({"path":path, "limit":1, "includeSource":false});
        self.app
            .state::<Storage>()
            .card_tool("list_cards", &query, scope)
            .is_ok_and(|result| result["revision"].as_u64() == Some(revision))
    }

    /// 内置工具在预览和最终写入前均核对根运行与卡片库，外部 MCP 仍走独立弹窗。
    fn execute_in_run(
        &self,
        control: &crate::services::agent_tasks::AgentControl,
        name: &str,
        args: &Value,
        scope: &[String],
    ) -> Result<Value, CommandError> {
        let root = crate::agent_writes::root(&self.app, &control.owner, &control.snapshot().id)?;
        let dir = self.app.state::<Storage>().cards_dir();
        if !std::ptr::eq(root.as_ref(), control)
            || dir.as_deref().and_then(std::path::Path::parent)
                != Some(std::path::Path::new(&control.root))
        {
            return Err(CommandError::new(
                "VAULT_CHANGED",
                "知识库已切换，请重新确认",
            ));
        }
        if control.is_cancelled() {
            return Err(CommandError::new("AGENT_CANCELLED", "已停止"));
        }
        self.execute(name, args, scope)
    }

    /// 确认仅适用于这一份不可变的操作和刚预览的版本，等待期间不持有任何文件或卡片锁。
    fn manage<'a>(
        &'a self,
        name: &'a str,
        args: &'a Value,
        scope: &'a [String],
    ) -> AgentFuture<'a, Value> {
        Box::pin(async move {
            if !needs_confirmation(name, args) {
                return self.execute(name, args, scope);
            }
            let storage = self.app.state::<Storage>();
            let root = storage.cards_dir();
            let mut request = args.clone();
            request["dryRun"] = json!(true);
            let preview = storage.card_tool(name, &request, scope)?;
            self.confirm(&preview, args["mode"] == "permanent").await?;
            if root != storage.cards_dir() {
                return Err(CommandError::new(
                    "VAULT_CHANGED",
                    "知识库已切换，请重新确认",
                ));
            }
            request["dryRun"] = json!(false);
            request["expectedRevision"] = preview["beforeRevision"].clone();
            self.execute(name, &request, scope)
        })
    }
}

/// 预览无需弹窗。缺少明确删除意图时直接交给存储拒绝，不能以默认值补足授权。
fn needs_confirmation(name: &str, args: &Value) -> bool {
    args["dryRun"] != true
        && args["confirmDelete"] == true
        && match name {
            "delete_card" => matches!(args["mode"].as_str(), None | Some("trash" | "permanent")),
            "batch_edit_cards" => args["operations"]
                .as_array()
                .is_some_and(|ops| ops.iter().any(|op| op["action"] == "delete")),
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 工具自报确认也必须交由桌面授权，预览和非破坏性操作不弹窗。
    fn deletion_is_bound_to_a_native_prompt() {
        let mut action = json!({"mode":"permanent","confirmDelete":true});
        assert!(needs_confirmation("delete_card", &action));
        action["dryRun"] = json!(true);
        assert!(!needs_confirmation("delete_card", &action));
        assert!(needs_confirmation(
            "batch_edit_cards",
            &json!({"confirmDelete":true,"operations":[{"action":"delete"}]})
        ));
        assert!(!needs_confirmation(
            "delete_card",
            &json!({"mode":"restore"})
        ));
    }
}
