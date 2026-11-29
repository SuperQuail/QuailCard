//! MCP 拆卡状态机：为外部客户端托管多步锚点拆卡会话（generationId）。
//!
//! 复用既有 `GenerationSession`、`read_material` 与 `Storage::adopt_cards` 校验规则，
//! 确保外部 Agent 生成的卡片与内置拆卡拥有完全一致的 UTF-16 行锚点、去重与 hash 保护。

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use tokio::sync::Mutex;

use super::ports::McpHost;
use crate::{
    ai::generation_mode_prompt,
    error::CommandError,
    models::AdoptCardsInput,
    services::{agent_ports::PreparedGeneration, generation_round::material::read_material},
};

/// 单个拆卡会话空闲过期时长（30 分钟），防止异常中断长期占用内存。
const SESSION_TTL: Duration = Duration::from_secs(30 * 60);
/// 同时活跃的拆卡会话上限。
const MAX_GENERATION_SESSIONS: usize = 32;

/// 单个活跃的 MCP 拆卡会话。
struct ActiveGeneration {
    prepared: PreparedGeneration,
    seen_lines: HashSet<String>,
    last_used: Instant,
}

/// 线程安全的拆卡会话存储；切库或停止服务时整体清空，防止跨库误采纳。
#[derive(Default)]
pub(crate) struct GenerationStore {
    sessions: Mutex<HashMap<String, ActiveGeneration>>,
}

impl GenerationStore {
    /// 清空全部进行中的拆卡会话（切库/离开 Vault 时调用）。
    pub(crate) async fn clear(&self) {
        self.sessions.lock().await.clear();
    }

    /// 启动新的拆卡会话：校验笔记快照、构造固定行号会话并返回 `generationId`。
    pub(crate) async fn start(
        &self,
        host: &dyn McpHost,
        path: &str,
        kind: &str,
    ) -> Result<Value, CommandError> {
        let prepared = host.prepare_generation(path, kind).await?;
        let prompt = generation_mode_prompt(&prepared.input)?;
        let generation_id = uuid::Uuid::now_v7().to_string();
        let response = json!({
            "generationId": generation_id,
            "path": prepared.path,
            "kind": prepared.kind,
            "expectedNoteHash": prepared.expected_note_hash,
            "instruction": prompt,
        });
        let mut guard = self.sessions.lock().await;
        evict_expired(&mut guard);
        if guard.len() >= MAX_GENERATION_SESSIONS {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, session)| session.last_used)
                .map(|(key, _)| key.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(
            generation_id,
            ActiveGeneration {
                prepared,
                seen_lines: HashSet::new(),
                last_used: Instant::now(),
            },
        );
        Ok(response)
    }

    /// 分页读取指定拆卡会话的固定材料快照（1-based 行号）。
    pub(crate) async fn read_material(
        &self,
        generation_id: &str,
        offset: Option<usize>,
        limit: Option<usize>,
    ) -> Result<Value, CommandError> {
        let mut guard = self.sessions.lock().await;
        evict_expired(&mut guard);
        let active = guard.get_mut(generation_id).ok_or_else(missing_session)?;
        active.last_used = Instant::now();
        let mut window = serde_json::Map::new();
        if let Some(offset) = offset {
            window.insert("offset".into(), json!(offset));
        }
        if let Some(limit) = limit {
            window.insert("limit".into(), json!(limit));
        }
        let (value, _) = read_material(
            &active.prepared.input.source_text,
            &Value::Object(window),
            &mut active.seen_lines,
        )
        .map_err(|message| CommandError::new("INVALID_MATERIAL_WINDOW", message))?;
        Ok(value)
    }

    /// 按 `itemId` 增量提交或修正考点计划。
    pub(crate) async fn plan_cards(
        &self,
        generation_id: &str,
        items: Value,
        remove_item_ids: Option<Value>,
    ) -> Result<Value, CommandError> {
        let mut guard = self.sessions.lock().await;
        evict_expired(&mut guard);
        let active = guard.get_mut(generation_id).ok_or_else(missing_session)?;
        active.last_used = Instant::now();
        let mut payload = serde_json::Map::new();
        payload.insert("items".into(), items);
        if let Some(removed) = remove_item_ids {
            payload.insert("removeItemIds".into(), removed);
        }
        let summary = active
            .prepared
            .session
            .submit_plan(&active.prepared.input, Value::Object(payload))
            .map_err(|error| CommandError::new(error.code, error.message))?;
        let ok = summary.errors.is_empty();
        let mut value = json!(summary);
        value["ok"] = json!(ok);
        value["instruction"] = json!(if ok {
            "按 pendingItems 的 itemId 调用 emit_card；已有条目已保留，不要重交整表。"
        } else {
            "有效条目已保留，仅按 errors 中的 itemId 修正失败条目后再继续。"
        });
        Ok(value)
    }

    /// 按 `itemId` 落地单张卡片草稿并自动计算 UTF-16 来源锚点。
    pub(crate) async fn emit_card(
        &self,
        generation_id: &str,
        schema_version: u64,
        type_id: &str,
        item_id: &str,
        fields: Value,
    ) -> Result<Value, CommandError> {
        let mut guard = self.sessions.lock().await;
        evict_expired(&mut guard);
        let active = guard.get_mut(generation_id).ok_or_else(missing_session)?;
        active.last_used = Instant::now();
        if !active.prepared.session.has_plan() {
            return Err(CommandError::new(
                "PLAN_REQUIRED",
                "请先用 plan_cards 提交考点清单，再调用 emit_card",
            ));
        }
        let args = json!({
            "schema_version": schema_version,
            "type_id": type_id,
            "itemId": item_id,
            "fields": fields,
        });
        let (index, canonical) = active
            .prepared
            .session
            .prepare_emit(args)
            .map_err(|error| CommandError::new(error.code, error.message))?;
        active
            .prepared
            .session
            .accept(&active.prepared.input, canonical)
            .map_err(|error| CommandError::new(error.code, error.message))?;
        active.prepared.session.mark_plan_emitted(index);
        Ok(json!({
            "accepted": true,
            "generated": active.prepared.session.generated(),
            "remaining": active.prepared.session.remaining(),
            "planPending": active.prepared.session.pending_keywords().len(),
        }))
    }

    /// 结束拆卡会话并产出校验后的草稿；`adopt=true` 时经后端复核 hash 后直接写入卡片库。
    pub(crate) async fn finish(
        &self,
        host: &dyn McpHost,
        generation_id: &str,
        reason: &str,
        adopt: bool,
    ) -> Result<Value, CommandError> {
        let reason = reason.trim();
        if reason.is_empty() || reason.chars().count() > 500 {
            return Err(CommandError::validation(
                "reason 长度必须在 1 到 500 字符之间",
            ));
        }
        let prepared = {
            let mut guard = self.sessions.lock().await;
            evict_expired(&mut guard);
            let active = guard.get(generation_id).ok_or_else(missing_session)?;
            let pending = active.prepared.session.pending_keywords();
            if !pending.is_empty() {
                return Err(CommandError::new(
                    "PLAN_INCOMPLETE",
                    format!(
                        "清单还有 {} 条未落地：{}；请继续调用 emit_card 或先更新 plan_cards",
                        pending.len(),
                        pending.join("、")
                    ),
                ));
            }
            guard.remove(generation_id).unwrap().prepared
        };
        let path = prepared.path.clone();
        let kind = prepared.kind.clone();
        let expected_vault_path = prepared.expected_vault_path.clone();
        let expected_note_hash = prepared.expected_note_hash.clone();
        let result = prepared.session.finish(Some(reason.to_string()));
        let adoption = if adopt && !result.cards.is_empty() {
            let input = AdoptCardsInput {
                expected_vault_path: expected_vault_path.clone(),
                expected_note_hash: expected_note_hash.clone(),
                note_path: path.clone(),
                kind: kind.clone(),
                cards: result.cards.clone(),
            };
            Some(host.adopt_generated_cards(input).await?)
        } else {
            None
        };
        Ok(json!({
            "finished": true,
            "path": path,
            "kind": kind,
            "adopted": adoption.is_some(),
            "adoption": adoption,
            "cards": result.cards,
            "warnings": result.warnings,
            "stopReason": reason,
        }))
    }
}

/// 清理超过空闲时限的拆卡会话。
fn evict_expired(sessions: &mut HashMap<String, ActiveGeneration>) {
    let now = Instant::now();
    sessions.retain(|_, session| now.duration_since(session.last_used) <= SESSION_TTL);
}

/// 统一的拆卡会话缺失错误。
fn missing_session() -> CommandError {
    CommandError::new(
        "GENERATION_SESSION_MISSING",
        "拆卡会话不存在、已结束或已过期，请重新调用 start_card_generation",
    )
}
