//! 供应商 wire 适配器：每个协议一个文件，只依赖 ai::llm 的中立词汇。

#[path = "anthropic.rs"]
pub(crate) mod anthropic;
#[path = "chat.rs"]
pub(crate) mod chat;
mod openai_tools;
#[path = "responses.rs"]
pub(crate) mod responses;

#[cfg(test)]
#[path = "contract_tests.rs"]
mod contract_tests;

use std::sync::Arc;

use crate::ai::llm::adapter::{route_key, AdapterRegistry};
use crate::error::CommandError;

/// Agent 固定规则与动态范围的边界，未声明边界的普通生成请求沿用原协议。
fn agent_prefix(system: &str) -> Option<(&str, &str)> {
    system
        .find("\n本轮允许范围：")
        .filter(|index| *index > 0)
        .map(|index| system.split_at(index))
}

/// 把内置协议注册进运行时；新增协议只需在这里加一行。
pub(crate) fn register_builtin(registry: &AdapterRegistry) -> Result<(), CommandError> {
    registry.register(
        &[route_key("api_key", "OpenAI Compatible")],
        Arc::new(chat::Chat),
    )?;
    registry.register(
        &[route_key("api_key", "Anthropic Messages")],
        Arc::new(anthropic::Anthropic),
    )?;
    registry.register(
        &[route_key("openai_oauth", "OpenAI Compatible")],
        Arc::new(responses::Responses),
    )
}
