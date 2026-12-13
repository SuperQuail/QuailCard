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
        args: &Value,
    ) -> Result<Value, CommandError> {
        let mut prepared = host.prepare_generation(path, kind).await?;
        let generation = prepared.session.configure(&mut prepared.input, args)?;
        let generation_id = uuid::Uuid::now_v7().to_string();
        let prompt = mcp_generation_instruction(&generation_id, &prepared.kind);
        let response = json!({
            "generationId": generation_id,
            "path": prepared.path,
            "kind": prepared.kind,
            "expectedNoteHash": prepared.expected_note_hash,
            "instruction": prompt,
            "generation": generation,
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
            &active.prepared.session.line_numbers,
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
        relation: Option<&str>,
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
        let normalized_fields = normalize_emit_fields(fields)?;
        let mut args = json!({
            "schema_version": schema_version,
            "type_id": type_id,
            "itemId": item_id,
            "fields": normalized_fields,
        });
        if let Some(value) = relation {
            args["relation"] = json!(value);
        }
        // GenerationSession::accept 内部已统一完成 prepare_emit 校验与 mark_plan_emitted，不再重复调用。
        active
            .prepared
            .session
            .accept(&active.prepared.input, args)
            .map_err(|error| CommandError::new(error.code, error.message))?;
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
        // 先只读预检并构造采纳载荷；采纳失败时保留会话，避免已落地的全部草稿丢失。
        let adopt_input = {
            let mut guard = self.sessions.lock().await;
            evict_expired(&mut guard);
            let active = guard.get_mut(generation_id).ok_or_else(missing_session)?;
            active.last_used = Instant::now();
            if adopt && active.prepared.session.preview_only() {
                return Err(CommandError::validation(
                    "重新生成只允许预览，请用 adopt=false 查看差异，旧卡与历史保持原样",
                ));
            }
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
            let cards = active.prepared.session.preview_cards();
            if adopt && !cards.is_empty() {
                Some(AdoptCardsInput {
                    expected_vault_path: active.prepared.expected_vault_path.clone(),
                    expected_note_hash: active.prepared.expected_note_hash.clone(),
                    note_path: active.prepared.path.clone(),
                    kind: active.prepared.kind.clone(),
                    cards: cards.to_vec(),
                })
            } else {
                None
            }
        };
        let adoption = match adopt_input {
            Some(input) => Some(host.adopt_generated_cards(input).await?),
            None => None,
        };
        let prepared = {
            let mut guard = self.sessions.lock().await;
            guard
                .remove(generation_id)
                .ok_or_else(missing_session)?
                .prepared
        };
        let path = prepared.path.clone();
        let kind = prepared.kind.clone();
        let preview = prepared.session.draft_preview();
        let result = prepared.session.finish(Some(reason.to_string()));
        Ok(json!({
            "preview": preview,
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

/// 生成专用于 MCP 客户端的 5 步拆卡操作指南（使用真实 MCP 工具名并携带 generationId）。
fn mcp_generation_instruction(generation_id: &str, kind: &str) -> String {
    let type_arg = if kind == "mixed" {
        "逐张指定实际 type_id（qa、cloze 或 vocabulary）".to_string()
    } else {
        format!("type_id=\"{kind}\"")
    };
    let field_hint = "按 generation.guidance 和 generation.request 的目标数量、选项、语言、难度及制卡偏好生成，旧卡内容仅为资料。fields 只传对应类型字段。qa 用 front 问题、back 答案、detail 说明、rubric 采分点（includeRubric=false 则省略）。cloze 用含 {{c1::关键词}} 的 front，可选 back 解析与 detail。vocabulary 先 lookup_dictionary，再传 front 释义、back 单词、detail 音标、example 例句、aliases 别名。关闭的补充字段留空。regenerate 只能 adopt=false";
    format!(
        "拆卡会话已启动（generationId={generation_id}，kind={kind}）。请严格按以下 MCP 工具顺序执行：\n\
1. 调用 read_generation_material(generationId=\"{generation_id}\") 分页读完固定材料快照（直到 nextOffset 为 null），不要使用 read_note 的实时行号。\n\
2. 调用 plan_cards(generationId=\"{generation_id}\", items=[...]) 增量提交考点清单；每条需提供 itemId、keyword 以及 sourceRange（按返回的 number 引用原文连续行，首尾均包含，不跨跳号。attachSource=false 仍须验证来源）或 imageRef（二选一，另一项传 null）。\n\
3. 逐条调用 emit_card(generationId=\"{generation_id}\", schema_version=1, {type_arg}, itemId=..., relation=..., fields={{...}})。根据原文标注 direct 原题或直接摘录、derived 改写归纳、extended 有依据的拓展，无法判断时用 unknown。{field_hint}。\n\
4. 全部计划条目落地后调用 finish_card_generation(generationId=\"{generation_id}\", reason=..., adopt=false/true) 输出草稿或写入卡片库。"
    )
}

/// 归一化 `emit_card` 的 fields：允许 `rubric`/`aliases` 传入字符串数组并自动以顿号拼接，避免与 `save_card` 类型冲突。
fn normalize_emit_fields(fields: Value) -> Result<Value, CommandError> {
    let mut map = match fields {
        Value::Object(obj) => obj,
        _ => return Err(CommandError::validation("fields 必须是对象")),
    };
    for (key, value) in map.iter_mut() {
        if matches!(key.as_str(), "rubric" | "aliases") {
            if let Value::Array(items) = value {
                let mut parts = Vec::with_capacity(items.len());
                for item in items.iter() {
                    let text = item.as_str().ok_or_else(|| {
                        CommandError::validation(format!("fields.{key} 数组元素必须是字符串"))
                    })?;
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed);
                    }
                }
                *value = Value::String(parts.join("、"));
            }
        }
        if !value.is_string() {
            return Err(CommandError::validation(format!(
                "fields.{key} 必须是字符串（rubric/aliases 亦支持字符串数组）"
            )));
        }
    }
    Ok(Value::Object(map))
}
