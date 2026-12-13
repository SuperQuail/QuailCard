//! 验收引用来自已保存会话，文本结论只证明产出存在，不证明语义正确。
use super::*;

/// 向模型提供有界收据目录，避免让模型猜测内部 UUID。
pub(super) fn available(turn: &AgentTurn<'_>) -> Vec<Value> {
    turn.session.messages.iter().skip(start(turn)).rev().filter_map(|message| {
        if message.kind == "text" && message.role == "assistant" {
            return Some(json!({"receiptRef":format!("message:{}",message.id),"summary":message.content.chars().take(160).collect::<String>()}));
        }
        if message.kind == "exchange" {
            let entries = message.data["results"].as_array()?.iter().filter_map(|result| {
                let value: Value = serde_json::from_str(result["content"].as_str()?).ok()?;
                let id = result["tool_call_id"].as_str()?;
                let name = business_tool(turn, message, id)?;
                let data = &value["result"];
                let mut entry = json!({"receiptRef":format!("tool:{id}"),"tool":name,"path":data["path"],
                    "successful":value["ok"] == true && usable_result(name, data, &turn.input.selected_paths)});
                if CARD_WRITES.contains(&name) {
                    for key in ["revision", "beforeCount", "afterCount", "activeBefore", "activeAfter", "dryRun", "applied", "undoId"] {
                        entry[key] = data[key].clone();
                    }
                    entry["changeCount"] = json!(data["changes"].as_array().map(Vec::len));
                }
                Some(entry)
            }).collect::<Vec<_>>();
            return Some(json!({"tools":entries}));
        }
        None
    }).take(24).collect()
}

/// 读取类收据复验当前 hash；写入类收据复验保存后的 hash，拒绝资料变化后的旧证据。
pub(super) fn exists(turn: &AgentTurn<'_>, reference: &str, success: bool) -> bool {
    if let Some(id) = reference.strip_prefix("message:") {
        return turn.session.messages.iter().skip(start(turn)).any(|m| {
            m.id == id && m.role == "assistant" && m.kind == "text" && !m.content.trim().is_empty()
        });
    }
    let Some(id) = reference.strip_prefix("tool:") else {
        return false;
    };
    turn.session
        .messages
        .iter()
        .skip(start(turn))
        .filter(|m| m.kind == "exchange")
        .any(|m| {
            m.data["results"].as_array().is_some_and(|results| {
                results.iter().any(|result| {
                    if result["tool_call_id"] != id {
                        return false;
                    }
                    let Some(content) = result["content"].as_str() else {
                        return false;
                    };
                    let Ok(value) = serde_json::from_str::<Value>(content) else {
                        return false;
                    };
                    if success && value["ok"] != true {
                        return false;
                    }
                    if !success {
                        return value.get("ok").is_some();
                    }
                    let data = &value["result"];
                    let Some(name) = business_tool(turn, m, id) else {
                        return false;
                    };
                    if !usable_result(name, data, &turn.input.selected_paths) {
                        return false;
                    }
                    if CARD_WRITES.contains(&name) {
                        return current_versions(data, |path, version| {
                            turn.ports.cards.matches_revision(
                                path,
                                version,
                                &turn.input.selected_paths,
                            )
                        });
                    }
                    let expected = data["hash"].as_str().or_else(|| data["afterHash"].as_str());
                    if let (Some(path), Some(hash)) = (data["path"].as_str(), expected) {
                        if !turn.input.selected_paths.is_empty()
                            && !turn.input.selected_paths.iter().any(|p| p == path)
                        {
                            return false;
                        }
                        return turn
                            .ports
                            .repository
                            .read(path)
                            .is_ok_and(|note| note["hash"] == hash);
                    }
                    true
                })
            })
        })
}

/// 最近一次目标定义变更之前的产出不作为当前目标的新验收收据。
fn start(turn: &AgentTurn<'_>) -> usize {
    let Some(goal) = &turn.session.goal else {
        return 0;
    };
    turn.session
        .messages
        .iter()
        .rposition(|m| m.data["goalReset"] == true && m.data["goal"]["id"] == goal.id)
        .map(|index| index + 1)
        .unwrap_or(0)
}

/// 状态管理工具不证明业务完成；拒绝拿 get_goal 或 update_plan 自我背书。
fn business_tool<'a>(
    turn: &AgentTurn<'_>,
    exchange: &'a crate::agent_models::AgentMessage,
    id: &str,
) -> Option<&'a str> {
    let calls = exchange.data["calls"].as_array()?;
    let mut matches = calls.iter().filter(|call| call["id"] == id);
    let name = matches.next()?["name"].as_str()?;
    (matches.next().is_none()
        && turn.registered.iter().any(|tool| tool.spec.name == name)
        && !["remember", "start_review", "generate_cards"].contains(&name))
    .then_some(name)
}

use crate::services::card_tools::CARD_WRITES;

/// 目录和验收使用同一判据。预览、空变更和越界路径均不能作为已写入证明。
fn usable_result(name: &str, data: &Value, scope: &[String]) -> bool {
    if data["dryRun"] == true {
        return false;
    }
    if !CARD_WRITES.contains(&name) {
        return true;
    }
    let Some(path) = data["path"].as_str().filter(|s| !s.trim().is_empty()) else {
        return false;
    };
    // 移动和撤销可能同时涉及多个文档，恢复目标后按本轮授权重新核对。
    let allowed = |path: &str| scope.is_empty() || scope.iter().any(|p| p == path);
    if !allowed(path)
        || data["paths"]
            .as_array()
            .is_some_and(|paths| paths.iter().any(|p| !p.as_str().is_some_and(allowed)))
    {
        return false;
    }
    if data["applied"] == false || data["changed"] == false {
        return false;
    }
    let nonempty = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    // 旧单删只返回原卡片身份；带批量字段的结果绝不能降级走旧格式。
    if name == "delete_card" && data.get("dryRun").is_none() && data.get("changes").is_none() {
        return nonempty(&data["id"]);
    }
    data["dryRun"] == false
        && (data["revision"].is_u64() || nonempty(&data["revision"]))
        && ["beforeCount", "afterCount", "activeBefore", "activeAfter"]
            .iter()
            .all(|key| data[*key].is_u64())
        && data["changes"].as_array().is_some_and(|changes| {
            !changes.is_empty()
                && changes
                    .iter()
                    .all(|c| nonempty(&c["action"]) && nonempty(&c["cardId"]))
        })
}

/// 在完成目标前复核每篇涉及的文档。移动的任一端已变或批次已撤销时不能沿用旧证据。
fn current_versions(data: &Value, matches: impl Fn(&str, u64) -> bool) -> bool {
    let Some(documents) = data["documents"].as_array() else {
        return false;
    };
    let Some(paths) = data["paths"].as_array() else {
        return false;
    };
    paths.contains(&data["path"])
        && paths.len() == documents.len()
        && paths.iter().all(|path| {
            let Some(owner) = path.as_str() else {
                return false;
            };
            documents
                .iter()
                .find(|doc| doc["path"] == *path)
                .and_then(|doc| doc["revision"].as_u64())
                .is_some_and(|revision| matches(owner, revision))
        })
}

#[test]
/// 仅主文档仍然匹配不足以证明跨文档操作依然成立。
fn moved_card_receipt_rechecks_both_documents() {
    let mut result = json!({"path":"a.md","paths":["a.md","b.md"],
        "documents":[{"path":"a.md","revision":2},{"path":"b.md","revision":3}]});
    assert!(current_versions(&result, |path, rev| (path, rev)
        == ("a.md", 2)
        || (path, rev) == ("b.md", 3)));
    assert!(!current_versions(&result, |_, rev| rev == 2));
    result["documents"].as_array_mut().unwrap().pop();
    assert!(!current_versions(&result, |_, _| true));
}

/// 更新内容不一定改变数量；只接受实际应用且逐卡可追溯的结果，预览仍留在原交换中。
#[test]
fn card_receipts_require_real_changes_in_scope() {
    let result = json!({"path":"a.md", "revision":42, "beforeCount":2, "afterCount":2,
        "activeBefore":1, "activeAfter":1, "dryRun":false, "undoId":"undo-1",
        "changes":[{"action":"update", "cardId":"card-1"}]});
    for name in CARD_WRITES {
        assert!(usable_result(name, &result, &["a.md".into()]));
        assert!(!usable_result(name, &result, &["b.md".into()]));
        let mut moved = result.clone();
        moved["paths"] = json!(["a.md", "b.md"]);
        assert!(!usable_result(name, &moved, &["a.md".into()]));
        for (key, value) in [
            ("dryRun", json!(true)),
            ("applied", json!(false)),
            ("changed", json!(false)),
            ("changes", json!([])),
            ("changes", json!([{"action":"update"}])),
        ] {
            let mut invalid = result.clone();
            invalid[key] = value;
            assert!(!usable_result(name, &invalid, &[]));
        }
    }
    assert!(usable_result(
        "delete_card",
        &json!({"path":"a.md", "id":"c"}),
        &[]
    ));
}

/// 待采纳关联当前目标定义，而非所有历史草稿；采纳事实跨重启保留。
pub(in crate::services::agent) fn pending_drafts(turn: &AgentTurn<'_>) -> bool {
    let Some(goal) = &turn.session.goal else {
        return false;
    };
    turn.session
        .messages
        .iter()
        .skip(start(turn))
        .any(|message| {
            message.kind == "drafts"
                && message.data["goalId"] == goal.id
                && message.data["adoptionResolved"] != true
                && message.data["cards"]
                    .as_array()
                    .is_some_and(|cards| !cards.is_empty())
        })
}
