//! 与实际工具调用同时生成中立详情。原先的简短摘要与审计结果继续独立使用。
use super::{details, preview, safety};
use crate::agent_models::{AgentMessage, AgentSession, ToolDelivery};
use serde_json::{json, Value};
use std::time::Duration;

/// 在校验前捕获参数，因此被拒绝的调用和正常调用使用同一入口。
pub(crate) fn call(id: &str, name: &str, arguments: &Value) -> Value {
    let (input, truncated) = safety::clean(arguments);
    json!({"id":id, "name":name, "arguments":super::safe_arguments(arguments),
        "inspection":{"version":1,"input":input,"truncated":truncated,"delivery":ToolDelivery::Pending}})
}

/// 把本地消息身份附在历史副本上，避免不同轮次复用同一调用编号导致错配。
/// contextId 已由请求桥与预算计算排除，不能进入供应商内容或充当工具实参。
pub(crate) fn complete(
    call: &mut Value,
    message: &str,
    elapsed: Duration,
    mut history: Value,
) -> Value {
    call["inspection"]["durationMs"] = json!(elapsed.as_millis().min(u64::MAX as u128) as u64);
    history["contextId"] = json!(message);
    history
}

/// 生成缩略图时不读取磁盘或访问网络，也不修改发送给模型的原图。
pub(crate) fn pictures<'a>(
    call: &mut Value,
    session: &str,
    message: &str,
    index: usize,
    images: impl Iterator<Item = &'a str>,
) {
    if let Some(id) = preview::store(session, message, index, images) {
        call["inspection"]["preview"] = json!(id);
    }
}

/// 同一次用户请求中只有最后一批工具可能还在等待第一次回传。
fn last_batch(session: &mut AgentSession) -> Option<&mut AgentMessage> {
    session
        .messages
        .iter_mut()
        .rev()
        .take_while(|m| !(m.role == "user" && m.kind == "text"))
        .find(|m| m.kind == "exchange")
}

/// 请求开始时先标为无法确认，网络失败或等待期间的取消不能当成已送达。
pub(crate) fn attempting(session: &mut AgentSession) -> bool {
    let Some(message) = last_batch(session) else {
        return false;
    };
    let mut pending = false;
    for call in message.data["calls"].as_array_mut().into_iter().flatten() {
        let trace = &mut call["inspection"];
        if trace["version"] == 1 && trace["delivery"] == "pending" {
            trace["delivery"] = json!(ToolDelivery::Unknown);
            pending = true;
        }
    }
    pending
}

/// 正常结束、等待用户或在下次模型调用前取消时，剩余结果没有发送。
pub(crate) fn close(session: &mut AgentSession) {
    let Some(message) = last_batch(session) else {
        return;
    };
    for call in message.data["calls"].as_array_mut().into_iter().flatten() {
        if call["inspection"]["version"] == 1 && call["inspection"]["delivery"] == "pending" {
            call["inspection"]["delivery"] = json!(ToolDelivery::NotSent);
        }
    }
}

/// 模型成功响应后，对照经过预算压缩、确实交给本次请求的同一历史切片。
/// 原文不变时只存引用语义，压缩后才保存不同的副本。后续请求不会覆盖首次记录。
pub(crate) fn delivered(session: &mut AgentSession, history: &[Value]) {
    let Some(message) = last_batch(session) else {
        return;
    };
    let Some(fields) = message.data.as_object_mut() else {
        return;
    };
    let mut updates = Vec::new();
    let Some(calls) = fields.get("calls").and_then(Value::as_array) else {
        return;
    };
    let results = fields
        .get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for (i, call) in calls.iter().enumerate() {
        if call["inspection"]["version"] != 1 || call["inspection"]["delivery"] != "unknown" {
            continue;
        }
        let Ok(Some(receipt)) = super::call_result(call, calls, results) else {
            continue;
        };
        let Some(original) = details::receipt_text(receipt) else {
            continue;
        };
        let mut matching = history.iter().filter(|m| {
            m["role"] == "tool" && m["contextId"] == message.id && m["tool_call_id"] == call["id"]
        });
        let Some(sent) = matching.next() else {
            updates.push((i, json!({"delivery":ToolDelivery::Omitted})));
            continue;
        };
        if matching.next().is_some() {
            continue;
        }
        let Some(raw) = details::receipt_text(sent) else {
            continue;
        };
        let pictures = sent["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|block| {
                block["type"] == "image_url"
                    && block["image_url"]["url"].as_str().is_some_and(|url| {
                        url.starts_with("data:image/") && url.contains(";base64,")
                    })
            })
            .count();
        let mut patch = json!({"sentChars":raw.chars().count(), "sentImageCount":pictures});
        if raw == original {
            patch["delivery"] = json!(ToolDelivery::Sent);
        } else {
            let Ok(mut compressed) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            if compressed["compressed"] != true {
                continue;
            }
            // 头尾摘录可能把凭据截成不能辨认的片段，源内容含秘密时整段摘录隐藏。
            if serde_json::from_str::<Value>(original).map_or(true, |v| safety::clean(&v).0 != v) {
                compressed["excerpt"] = json!("[摘录已脱敏]");
            }
            patch["delivery"] = json!(ToolDelivery::Compressed);
            patch["compressed"] = safety::clean(&compressed).0;
        }
        updates.push((i, patch));
    }
    for (i, patch) in updates {
        if let (Some(trace), Value::Object(values)) = (
            message.data["calls"][i]["inspection"].as_object_mut(),
            patch,
        ) {
            trace.extend(values);
        }
    }
}
