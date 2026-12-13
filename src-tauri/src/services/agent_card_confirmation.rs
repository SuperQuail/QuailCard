//! 内置 Agent 的破坏性操作只在本次调用栈内保留请求，界面只能决定是否继续。
use super::{CommandError, ToolContext, WriteAuthority};
use crate::{agent_models::PendingCardConfirmation, services::agent_tasks::AgentControl};
use serde_json::{json, Value};
use std::sync::LazyLock;

/// 在编辑器握手之前识别删除意图；模型的确认字段永远不能免除交互。
pub(crate) fn required(name: &str, args: &Value) -> bool {
    match name {
        "update_card_deck" | "update_word_group" => args["missingCardPolicy"] == "delete",
        "delete_card" => {
            args["dryRun"] != true
                && matches!(args["mode"].as_str(), None | Some("trash" | "permanent"))
        }
        "batch_edit_cards" => {
            args["dryRun"] != true
                && args["operations"]
                    .as_array()
                    .is_some_and(|ops| ops.iter().any(|op| op["action"] == "delete"))
        }
        _ => false,
    }
}

/// 标题只保留短文本，剥离链接目标、标签、控制字符与双向覆盖符。
fn title(text: &str) -> String {
    static MARKUP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"!?\[([^\]]*)\]\([^)]*\)|</?[a-zA-Z][^>]*>|\*\*|__|~~|`|[\u200b-\u200f\u202a-\u202e\u2066-\u2069]").unwrap()
    });
    MARKUP
        .replace_all(text, "$1")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}

/// 无根运行的直接调用及带路径写权的子代理都不能申请删除许可。
fn root<'a>(context: &'a ToolContext<'_>) -> Result<&'a AgentControl, CommandError> {
    context
        .control
        .filter(|_| matches!(context.write_scope, WriteAuthority::Root))
        .ok_or_else(|| CommandError::new("AGENT_WRITE_FORBIDDEN", "仅根会话可申请删除卡片"))
}

/// 先等待用户一次性决定，再请求保存。零张新增回收页的结构化更新仍须保存握手。
async fn authorize(
    context: &ToolContext<'_>,
    path: &str,
    action: &'static str,
    deleted: Vec<&str>,
    total_changes: usize,
) -> Result<(), CommandError> {
    let control = root(context)?;
    if !deleted.is_empty() {
        control
            .confirm_cards(PendingCardConfirmation {
                operation_id: context.operation.into(),
                path: path.into(),
                action,
                count: deleted.len(),
                total_changes,
                titles: deleted
                    .into_iter()
                    .map(title)
                    .filter(|s| !s.is_empty())
                    .take(5)
                    .collect(),
            })
            .await?;
    }
    control.confirm_write(path, context.operation).await?;
    if control.is_cancelled() {
        return Err(CommandError::new("AGENT_CANCELLED", "已停止"));
    }
    Ok(())
}

/// 存储在同一把写锁下重新检查预览版本；跨文档批次也锁定每个移动目标的版本。
pub(super) async fn execute(
    context: &ToolContext<'_>,
    name: &str,
    args: &Value,
) -> Result<Value, CommandError> {
    // 工具的删除意图和用户的一次性批准缺一不可。
    if args["confirmDelete"] != true {
        return Err(CommandError::new(
            "CARD_DELETE_CONFIRMATION_REQUIRED",
            "删除需要明确指定 confirmDelete=true，并等待用户确认",
        ));
    }
    let control = root(context)?;
    let invalid = || CommandError::validation("删除预览无效，请重新读取卡片");
    let path = args["path"].as_str().ok_or_else(invalid)?;
    let mut request = args.clone();
    request["dryRun"] = json!(true);
    let preview = context
        .cards
        .execute_in_run(control, name, &request, context.scope)?;
    let changes = preview["changes"].as_array().ok_or_else(invalid)?;
    let permanent = name == "delete_card" && args["mode"] == "permanent";
    let expected = if permanent { "permanent" } else { "delete" };
    let mut deleted = Vec::new();
    for row in changes {
        if matches!(row["action"].as_str(), Some("delete" | "permanent")) {
            if row["action"] != expected {
                return Err(invalid());
            }
            deleted.push(row["title"].as_str().unwrap_or_default());
        }
    }
    if deleted.is_empty() || preview["dryRun"] != true || preview["path"] != path {
        return Err(invalid());
    }
    request["expectedRevision"] = json!(preview["beforeRevision"].as_u64().ok_or_else(invalid)?);
    if let Some(ops) = request.get_mut("operations").and_then(Value::as_array_mut) {
        for op in ops.iter_mut().filter(|op| op["action"] == "move") {
            let revision = preview["documents"]
                .as_array()
                .ok_or_else(invalid)?
                .iter()
                .find(|doc| doc["path"] == op["targetPath"])
                .and_then(|doc| doc["revision"].as_u64())
                .ok_or_else(invalid)?;
            op["targetRevision"] = json!(revision);
        }
    }
    let action = if permanent { "permanent" } else { "trash" };
    authorize(context, path, action, deleted, changes.len()).await?;
    request["dryRun"] = json!(false);
    context
        .cards
        .execute_in_run(control, name, &request, context.scope)
}

/// 版本取自构造预览的原始字节，写入时仓库仍按同一 expectedHash 执行原子校验。
pub(super) fn check_source(content: &str, expected: &str) -> Result<(), CommandError> {
    use sha2::{Digest, Sha256};
    if format!("{:x}", Sha256::digest(content.as_bytes())) != expected {
        return Err(CommandError::new(
            "AGENT_NOTE_CONFLICT",
            "文档已变化，请重新读取",
        ));
    }
    Ok(())
}

/// 只统计领域更新后真的进入回收站的页面，使用旧标题，避免把本次新增页当作删除。
pub(super) async fn pages<T: PartialEq + Sync>(
    context: &ToolContext<'_>,
    path: &str,
    before: &[T],
    after: &[T],
    fields: impl Fn(&T) -> (&str, bool, &str) + Send,
) -> Result<(), CommandError> {
    let old: std::collections::HashMap<_, _> = before.iter().map(|p| (fields(p).0, p)).collect();
    let mut deleted = Vec::new();
    let mut total = 0;
    for page in after {
        let (id, trashed, _) = fields(page);
        let previous = old.get(id).copied();
        if previous != Some(page) {
            total += 1;
        }
        if let Some(previous) = previous {
            let (_, was_trashed, text) = fields(previous);
            if trashed && !was_trashed {
                deleted.push(text);
            }
        }
    }
    authorize(context, path, "trash", deleted, total).await
}
