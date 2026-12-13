//! 独立卡组（.qdeck）卡片物化：把 .qdeck 文档同步为可复习的 qa / cloze 卡片。
//!
//! 契约与单词组（storage/word_groups.rs）完全同构：
//! - 完整页新建或更新同 id 卡片，保留 review/history/createdAt；
//! - 草稿页不新建也不删已有卡片（防止编辑中间态丢失复习历史）；
//! - 页面 id 消失才删卡；跨笔记 id 冲突直接跳过。

use std::{collections::HashSet, path::Path};

use super::{
    card_files::persist_cards, card_records::CardRecord, cards::CardState, now_timestamp, Storage,
};
use crate::{
    card_deck::{self, CardDeckDocument, DeckCardFields},
    error::CommandError,
};

impl Storage {
    /// 保存回调可能晚于另一笔事务，交由共享同步入口在卡片锁内核实当前文档。
    pub(crate) fn sync_card_deck_cards(
        &self,
        note_path: &str,
        document: &CardDeckDocument,
    ) -> Result<bool, CommandError> {
        self.sync_structured_cards(note_path, document, card_deck::parse, materialize)
    }
}

/// 物化核心：按页面顺序重建卡片期望集合，仅变化时原子写盘并更新内存索引。
pub(super) fn materialize(
    state: &mut CardState,
    root: &Path,
    note_path: &str,
    document: &CardDeckDocument,
) -> Result<bool, CommandError> {
    let existing = state.notes.get(note_path).cloned().unwrap_or_default();
    let now = now_timestamp();
    let mut next: Vec<CardRecord> = Vec::with_capacity(document.cards.len());
    for (index, page) in document.cards.iter().enumerate() {
        let position = index as i64;
        let current = existing.iter().find(|card| card.id == page.id);
        if current.is_none() && page_id_owned_elsewhere(state, &page.id, note_path) {
            eprintln!(
                "CARD_DECK_CARD_SKIP(detail): id 已属于其他笔记 id={} note={note_path}",
                page.id
            );
            continue;
        }
        let mut card = match card_deck::card_fields(page) {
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
    persist_cards(root, note_path, &next)?;
    publish_cards(state, note_path, &existing, &next);
    Ok(true)
}

/// 判断页面 id 是否已被其它文档的卡片占用。
fn page_id_owned_elsewhere(state: &CardState, card_id: &str, note_path: &str) -> bool {
    state
        .card_note
        .get(card_id)
        .is_some_and(|owner| owner != note_path)
}

/// 刷新完整页卡片：保留调度状态、复习历史与创建时间。
fn update_complete_card(
    card: &CardRecord,
    fields: &DeckCardFields,
    position: i64,
    now: i64,
) -> CardRecord {
    let content_changed = card.kind != fields.kind
        || card.front != fields.front
        || card.back != fields.back
        || card.detail != fields.detail
        || !card.example.is_empty()
        || !card.source_ref.is_empty()
        || card.source.is_some()
        || !card.aliases.is_empty()
        || card.rubric_points != fields.rubric;
    CardRecord {
        id: card.id.clone(),
        status: card.status.clone(),
        kind: fields.kind.clone(),
        front: fields.front.clone(),
        back: fields.back.clone(),
        detail: fields.detail.clone(),
        example: String::new(),
        source_ref: String::new(),
        source: None,
        original_source: card.original_source.clone(),
        aliases: Vec::new(),
        rubric_points: fields.rubric.clone(),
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

/// 新建完整页卡片。
fn new_complete_card(
    card_id: &str,
    fields: &DeckCardFields,
    position: i64,
    now: i64,
) -> CardRecord {
    CardRecord {
        id: card_id.to_string(),
        kind: fields.kind.clone(),
        front: fields.front.clone(),
        back: fields.back.clone(),
        detail: fields.detail.clone(),
        rubric_points: fields.rubric.clone(),
        position,
        created_at: now,
        updated_at: now,
        ..CardRecord::default()
    }
}

/// 落盘成功后发布内存缓存并清理已消失卡片的反向与幂等索引。
fn publish_cards(
    state: &mut CardState,
    note_path: &str,
    previous: &[CardRecord],
    next: &[CardRecord],
) {
    let kept: HashSet<&str> = next.iter().map(|card| card.id.as_str()).collect();
    let removed: HashSet<&str> = previous
        .iter()
        .map(|card| card.id.as_str())
        .filter(|id| !kept.contains(id))
        .collect();
    for id in &removed {
        state.card_note.remove(*id);
    }
    if !removed.is_empty() {
        state
            .idempotency
            .retain(|_, owner| !removed.contains(owner.as_str()));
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
mod tests {
    use super::*;

    #[test]
    /// 重建完整页保留暂停状态，归档和回收站仅按显式标记变更。
    fn complete_card_preserves_suspension_and_trash() {
        let doc =
            card_deck::parse(r#"{"cards":[{"id":"a","front":"新题","back":"解答"}]}"#).unwrap();
        let fields = card_deck::card_fields(&doc.cards[0]).unwrap();
        let old = CardRecord {
            id: "a".into(),
            status: "suspended".into(),
            ..Default::default()
        };
        let mut card = update_complete_card(&old, &fields, 1, 2);
        assert_eq!(card.status, "suspended");
        crate::structured_update::reconcile_status(&mut card.status, true, false);
        assert_eq!(card.status, "archived");
        crate::structured_update::reconcile_status(&mut card.status, true, true);
        let rebuilt = update_complete_card(&card, &fields, 0, 3);
        assert_eq!(rebuilt.status, "trashed");
    }
}
