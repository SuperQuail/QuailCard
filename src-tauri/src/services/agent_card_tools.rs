//! 卡片工具的授权与对话投影。原始结果只交给模型与审计记录。
use super::{
    block, handlers::scoped, AgentFuture, CommandError, RegisteredTool, ToolContext, ToolEffect,
    ToolOutcome,
};
use crate::services::{agent_write_scope::WriteAuthority, card_tools};
use serde_json::{json, Value};

/// 使用声明时的固定名称绑定异步处理器，禁止通过参数选择其他操作。
pub(super) fn registry() -> Vec<RegisteredTool> {
    macro_rules! register {
        ($($name:ident),*) => { vec![$(RegisteredTool {
            spec:card_tools::spec(stringify!($name)),
            handler:Box::new(|_,_|Err(CommandError::validation("卡片操作必须异步执行"))),
            async_handler:Some(|ctx,args| run(ctx,args,stringify!($name))),
        }),*] };
    }
    card_tools::card_tool_names!(register)
}

/// 所有写操作只允许根会话执行，目的路径也必须属于当前的资料集合。
fn run<'a>(
    context: &'a ToolContext<'_>,
    args: &'a Value,
    name: &'static str,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let write = card_tools::checked(name, args)?.effect == ToolEffect::Mutate;
        if write && !matches!(context.write_scope, WriteAuthority::Root) {
            return Err(CommandError::new(
                "AGENT_WRITE_FORBIDDEN",
                "子会话不能修改卡片",
            ));
        }
        for path in card_tools::requested_paths(args) {
            scoped(context.scope, path)?;
            if write {
                context.write_scope.check_edit(path)?;
            }
        }
        let value = if super::confirmation::required(name, args) {
            super::confirmation::execute(context, name, args).await?
        } else {
            context.cards.manage(name, args, context.scope).await?
        };
        let message = (write && value["applied"] == true).then(|| {
            let deleted = name == "delete_card" && matches!(args["mode"].as_str(), None | Some("trash" | "permanent"));
            let label = match (name, args["mode"].as_str()) {
                ("undo_card_edit", _) => "已撤销卡片修改",
                ("create_cards", _) => "已追加卡片",
                ("set_card_status", _) if args["status"] == "suspended" => "已暂停复习",
                ("set_card_status", _) if args["status"] == "active" => "已恢复复习",
                ("set_card_status", _) | ("delete_card", Some("archive")) => "已归档卡片",
                ("delete_card", Some("unlink")) => "已解除原文关联",
                ("delete_card", Some("permanent")) => "已永久删除卡片",
                ("delete_card", Some("restore")) => "已从回收站恢复卡片",
                _ if deleted => "已移入回收站",
                _ => "已更新卡片",
            };
            let before = &value["activeBefore"];
            let after = &value["activeAfter"];
            let summary = if before == after {
                format!("{label}，当前文档有 {after} 张参与复习")
            } else {
                format!("{label}，当前文档参与复习的卡片从 {before} 张变为 {after} 张")
            };
            block("card",&summary,json!({
                "path":value["path"],"state":if deleted {"deleted"} else {"updated"},
                "front":value["front"],"beforeCount":value["beforeCount"],"afterCount":value["afterCount"],
                "activeBefore":value["activeBefore"],"activeAfter":value["activeAfter"]
            }))
        });
        Ok(ToolOutcome {
            value,
            message,
            ..Default::default()
        })
    })
}
