//! 单词组卡片物化：把 .qword 文档同步为可复习的 vocabulary 卡片。
//!
//! 单词组是事实来源，卡片是派生数据：每次保存后按页面顺序重建该笔记的
//! 卡片集合，保留已有卡片的复习状态、历史与创建时间；只有实际变化时才
//! 写盘。页面 id 属于其它笔记时跳过，绝不抢占别人的卡片。

use std::{collections::HashSet, path::Path};

use super::{
    card_files::persist_cards, card_records::CardRecord, cards::CardState, now_timestamp, Storage,
};
use crate::{
    error::CommandError,
    word_group::{self, WordCardFields, WordGroupDocument},
};

impl Storage {
    /// 保存回调可能晚于另一笔事务，交由共享同步入口在卡片锁内核实当前文档。
    pub(crate) fn sync_word_group_cards(
        &self,
        note_path: &str,
        document: &WordGroupDocument,
    ) -> Result<bool, CommandError> {
        self.sync_structured_cards(note_path, document, word_group::parse, materialize)
    }
}

/// 物化核心：按页面顺序重建卡片的期望集合，仅在内容变化时落盘并发布缓存。
///
/// 规则（与方案 3.3 一致）：
/// - 完整页（word+meaning）新建或更新同 id 卡片，保留 review/history/createdAt；
/// - 草稿页不新建卡片，已有同 id 卡片原样保留（只跟随页码，避免页面删除后
///   位置错乱），防止编辑中间态删掉复习历史；
/// - 页面 id 消失才删卡（连同历史与幂等键）；
/// - id 属于其它笔记时跳过并记日志，不抢占。
pub(super) fn materialize(
    state: &mut CardState,
    root: &Path,
    note_path: &str,
    document: &WordGroupDocument,
) -> Result<bool, CommandError> {
    let existing = state.notes.get(note_path).cloned().unwrap_or_default();
    let now = now_timestamp();
    let mut next: Vec<CardRecord> = Vec::with_capacity(document.words.len());
    for (index, page) in document.words.iter().enumerate() {
        let position = index as i64;
        let current = existing.iter().find(|card| card.id == page.id);
        if current.is_none() && page_id_owned_elsewhere(state, &page.id, note_path) {
            eprintln!(
                "WORD_GROUP_CARD_SKIP(detail): id 已属于其他笔记 id={} note={note_path}",
                page.id
            );
            continue;
        }
        let mut card = match word_group::card_fields(page) {
            Some(fields) => match current {
                Some(card) => update_complete_card(card, &fields, position, now),
                None => new_complete_card(&page.id, &fields, position, now),
            },
            None => {
                let Some(card) = current else { continue };
                let mut kept = card.clone();
                kept.position = position;
                kept
            }
        };
        crate::structured_update::reconcile_status(&mut card.status, page.archived, page.trashed);
        next.push(card);
    }
    if next == existing {
        return Ok(false);
    }
    // 先落盘再发布缓存：写入失败时内存仍是旧版本，调用方可重试。
    persist_cards(root, note_path, &next)?;
    publish_cards(state, note_path, &existing, &next);
    Ok(true)
}

/// 判断页面 id 是否已被其它笔记的卡片占用（跨笔记 id 必须跳过）。
fn page_id_owned_elsewhere(state: &CardState, card_id: &str, note_path: &str) -> bool {
    state
        .card_note
        .get(card_id)
        .is_some_and(|owner| owner != note_path)
}

/// 用页面字段刷新完整页卡片：保留复习状态、历史与创建时间。
///
/// 只有内容字段真的变了才更新 updated_at；页码平移属于派生信息，不制造
/// "内容已更新"的假象。
fn update_complete_card(
    card: &CardRecord,
    fields: &WordCardFields,
    position: i64,
    now: i64,
) -> CardRecord {
    let content_changed = card.kind != "vocabulary"
        || card.front != fields.front
        || card.back != fields.back
        || card.detail != fields.detail
        || card.example != fields.example
        || !card.source_ref.is_empty()
        || card.source.is_some()
        || !card.aliases.is_empty()
        || !card.rubric_points.is_empty();
    CardRecord {
        id: card.id.clone(),
        status: card.status.clone(),
        kind: "vocabulary".to_string(),
        front: fields.front.clone(),
        back: fields.back.clone(),
        detail: fields.detail.clone(),
        example: fields.example.clone(),
        source_ref: String::new(),
        source: None,
        original_source: card.original_source.clone(),
        aliases: Vec::new(),
        rubric_points: Vec::new(),
        position,
        created_at: card.created_at,
        updated_at: if content_changed {
            now
        } else {
            card.updated_at
        },
        review: card.review.clone(),
        history: card.history.clone(),
    }
}

/// 新建完整页卡片：默认调度状态（立即到期），来源与别名按契约留空。
fn new_complete_card(
    card_id: &str,
    fields: &WordCardFields,
    position: i64,
    now: i64,
) -> CardRecord {
    CardRecord {
        id: card_id.to_string(),
        kind: "vocabulary".to_string(),
        front: fields.front.clone(),
        back: fields.back.clone(),
        detail: fields.detail.clone(),
        example: fields.example.clone(),
        position,
        created_at: now,
        updated_at: now,
        ..CardRecord::default()
    }
}

/// 卡片文件写盘成功后发布内存缓存：补齐新 id 映射、移除消失卡片的历史索引。
fn publish_cards(
    state: &mut CardState,
    note_path: &str,
    previous: &[CardRecord],
    next: &[CardRecord],
) {
    let ids: HashSet<&str> = next.iter().map(|card| card.id.as_str()).collect();
    for card in previous {
        if !ids.contains(card.id.as_str()) {
            state.card_note.remove(&card.id);
            state.idempotency.retain(|_, card_id| card_id != &card.id);
        }
    }
    for card in next {
        state
            .card_note
            .insert(card.id.clone(), note_path.to_string());
    }
    if next.is_empty() {
        state.notes.remove(note_path);
    } else {
        state.notes.insert(note_path.to_string(), next.to_vec());
    }
}

#[cfg(test)]
#[path = "word_groups_tests.rs"]
mod tests;
