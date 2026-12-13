//! 历史详情只按已授权会话和公开行定位；不从原始模型协议补猜参数和发送结果。
use super::{call_result, details, identity, preview, safety};
use crate::{
    agent_models::{AgentMessage, AgentSession, AgentToolInspection, AgentToolRow, ToolDelivery},
    error::CommandError,
};
use serde_json::Value;

/// 摘要只增加固定状态、耗时和本地会话身份，不把正文带入轮询。
pub(super) fn attach(row: &mut AgentToolRow, session_id: &str, call: &Value) {
    if uuid::Uuid::parse_str(session_id).is_err() {
        return;
    }
    row.trace_session_id = Some(session_id.into());
    let trace = &call["inspection"];
    row.duration_ms = duration(trace);
    row.delivery = Some(delivery(trace));
}

/// 老记录没有计时或发送依据时保持缺失。
fn duration(trace: &Value) -> Option<u64> {
    trace["durationMs"]
        .as_u64()
        .filter(|ms| trace["version"] == 1 && *ms <= 9_007_199_254_740_991)
}

/// 只承认当前版本的封闭状态，未知字符串不作为界面数据。
fn delivery(trace: &Value) -> ToolDelivery {
    if trace["version"] == 1 {
        serde_json::from_value(trace["delivery"].clone()).unwrap_or_default()
    } else {
        ToolDelivery::Unknown
    }
}

/// 缺失、身份不明和配对歧义均拒绝，不提供任意文件或协议内容的查询接口。
fn unavailable() -> CommandError {
    CommandError::new(
        "TOOL_DETAIL_UNAVAILABLE",
        "该调用没有可核实的详情，或会话已经更新",
    )
}

/// 用下标定点查找，再复验消息哈希与完整行 ID，避免大历史逐条序列化。
fn locate<'a>(
    session: &'a AgentSession,
    row_id: &str,
) -> Result<(usize, &'a AgentMessage, usize), CommandError> {
    let (batch, ordinal) = row_id.rsplit_once('-').ok_or_else(unavailable)?;
    let (_, position) = batch.rsplit_once('-').ok_or_else(unavailable)?;
    let position: usize = position.parse().map_err(|_| unavailable())?;
    let ordinal: usize = ordinal.parse().map_err(|_| unavailable())?;
    let message = session.messages.get(position).ok_or_else(unavailable)?;
    if message.kind != "exchange" || format!("{}-{ordinal}", identity(message, position)) != row_id
    {
        return Err(unavailable());
    }
    Ok((position, message, ordinal))
}

/// 对比限定在同一会话内相邻的同名工具，包含同一批内的前一个调用。
fn previous(session: &AgentSession, position: usize, index: usize, name: &str) -> Option<Value> {
    for (i, message) in session.messages[..=position].iter().enumerate().rev() {
        if message.kind != "exchange" {
            continue;
        }
        let Some(calls) = message.data["calls"].as_array() else {
            continue;
        };
        let count = if i == position { index } else { calls.len() };
        if let Some(call) = calls.iter().take(count).rev().find(|c| c["name"] == name) {
            let trace = &call["inspection"];
            let results = message.data["results"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if trace["version"] != 1
                || trace["truncated"] == true
                || call_result(call, calls, results).is_err()
            {
                return None;
            }
            return trace.get("input").map(|v| safety::clean(v).0);
        }
    }
    None
}

/// 部分字段只有数值投影的旧版调用明确标注不完整，绝不解析 assistant/replay。
fn arguments(call: &Value, result: &mut AgentToolInspection) {
    let trace = &call["inspection"];
    if let Some(input) = trace.get("input").filter(|_| trace["version"] == 1) {
        let (value, truncated) = safety::clean(input);
        result.arguments = Some(value);
        result.partial_arguments = truncated || trace["truncated"] == true;
        result.truncated = result.partial_arguments;
    } else {
        result.partial_arguments = true;
        let legacy = details::safe_arguments(&call["arguments"]);
        if legacy.as_object().is_some_and(|fields| !fields.is_empty()) {
            result.arguments = Some(legacy);
        }
    }
}

/// 展示副本不影响回放与审计。计数按实际序列化文本码点计算，图片单列。
fn payload(receipt: &Value, trace: &Value, result: &mut AgentToolInspection) {
    let Some(raw) = details::receipt_text(receipt) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    if !value["ok"].is_boolean() || value["status"] == "notExecuted" {
        return;
    }
    result.result_chars = raw.chars().count();
    result.image_count = receipt["imageCount"].as_u64().unwrap_or(0).min(1_000_000);
    let (safe, truncated) = safety::clean(&value);
    result.truncated |= truncated
        || value["truncated"] == true
        || value["result"]["truncated"] == true
        || value["result"]["transcript"]["truncated"] == true;
    result.result = Some(safe);
    let sent = match result.delivery {
        ToolDelivery::Sent => result.result.clone(),
        ToolDelivery::Compressed => trace
            .get("compressed")
            .filter(|v| v["compressed"] == true)
            .map(|v| safety::clean(v).0),
        _ => return,
    };
    if sent.is_none() {
        result.delivery = ToolDelivery::Unknown;
        return;
    }
    result.sent = sent;
    result.sent_chars = trace["sentChars"]
        .as_u64()
        .and_then(|n| n.try_into().ok())
        .unwrap_or(0);
    result.sent_image_count = trace["sentImageCount"]
        .as_u64()
        .unwrap_or(0)
        .min(result.image_count);
}

/// 只为注册过的工具返回单次业务详情，未知工具或重复 ID 不得借用其他调用的结果。
pub(crate) fn inspect(
    session: &AgentSession,
    row_id: &str,
) -> Result<AgentToolInspection, CommandError> {
    let (position, message, index) = locate(session, row_id)?;
    let calls = message.data["calls"].as_array().ok_or_else(unavailable)?;
    let call = calls.get(index).ok_or_else(unavailable)?;
    let name = call["name"].as_str().ok_or_else(unavailable)?;
    if !crate::services::agent::registered_tool_names().contains(&name) {
        return Err(unavailable());
    }
    let results = message.data["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let receipt = call_result(call, calls, results).map_err(|_| unavailable())?;
    let trace = &call["inspection"];
    let mut result = AgentToolInspection {
        delivery: delivery(trace),
        duration_ms: duration(trace),
        ..Default::default()
    };
    arguments(call, &mut result);
    if !result.partial_arguments {
        result.previous_arguments = previous(session, position, index, name);
    }
    if let Some(receipt) = receipt {
        payload(receipt, trace, &mut result);
    }
    if let Some(preview_id) = trace["preview"].as_str().filter(|_| result.image_count > 0) {
        result.thumbnails = preview::load(&session.id, &message.id, index, preview_id);
    }
    Ok(result)
}

#[cfg(test)]
#[path = "agent_tool_inspection_tests.rs"]
mod tests;
