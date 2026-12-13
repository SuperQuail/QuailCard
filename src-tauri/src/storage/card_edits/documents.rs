//! 结构化文档是卡片正文的来源。只改受影响的页，保留行文、排序、草稿和已有身份。
use super::{conflict, CardRecord};
use crate::{
    card_deck::{self, DeckCardPage},
    error::CommandError,
    vaultfs::{documents::DocumentKind, VaultState},
    word_group,
};
use std::collections::HashMap;

/// 先对照原文与当前物化结果。外部改题未重扫时不能用旧缓存覆盖新页。
pub(super) fn load(
    vault: &VaultState,
    path: &str,
    cards: &[CardRecord],
) -> Result<String, CommandError> {
    let file = vault.agent_document_path(path)?;
    if !file.is_file() {
        return Err(CommandError::new("NOTE_NOT_FOUND", "卡片所属文档不存在"));
    }
    let text = std::fs::read_to_string(file)?;
    let by_id: HashMap<_, _> = cards.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut found = 0;
    match DocumentKind::of_path(path) {
        Some(DocumentKind::CardDeck) => {
            for page in &card_deck::parse(&text)?.cards {
                let Some(card) = by_id.get(page.id.as_str()) else {
                    if card_deck::card_fields(page).is_some() {
                        return Err(conflict());
                    }
                    continue;
                };
                found += 1;
                if let Some(fields) = card_deck::card_fields(page) {
                    if fields.front != card.front
                        || fields.back != card.back
                        || fields.kind != card.kind
                        || fields.detail != card.detail
                        || fields.rubric != card.rubric_points
                    {
                        return Err(conflict());
                    }
                }
                check_flags(card, page.archived, page.trashed)?;
            }
        }
        Some(DocumentKind::WordGroup) => {
            for page in &word_group::parse(&text)?.words {
                let Some(card) = by_id.get(page.id.as_str()) else {
                    if word_group::card_fields(page).is_some() {
                        return Err(conflict());
                    }
                    continue;
                };
                found += 1;
                if let Some(fields) = word_group::card_fields(page) {
                    if fields.front != card.front
                        || fields.back != card.back
                        || fields.detail != card.detail
                        || fields.example != card.example
                    {
                        return Err(conflict());
                    }
                }
                check_flags(card, page.archived, page.trashed)?;
            }
        }
        Some(DocumentKind::Markdown) => return Ok(text),
        _ => return Err(CommandError::validation("资料类型无效")),
    }
    if found != cards.len() {
        return Err(conflict());
    }
    Ok(text)
}

/// 未对账的隐藏页不得因另一题编辑而意外恢复。
fn check_flags(card: &CardRecord, archived: bool, trashed: bool) -> Result<(), CommandError> {
    if (trashed && card.status != "trashed") || (archived && !trashed && card.status != "archived")
    {
        return Err(conflict());
    }
    Ok(())
}

/// Markdown 永远只写镜像。结构化文档重建后重新走领域校验，写盘前即拦截所有超限输入。
pub(super) fn render(
    path: &str,
    text: &str,
    before: &[CardRecord],
    cards: &mut [CardRecord],
) -> Result<String, CommandError> {
    let old: HashMap<_, _> = before.iter().map(|card| (card.id.as_str(), card)).collect();
    let index: HashMap<_, _> = cards
        .iter()
        .enumerate()
        .map(|(i, card)| (card.id.clone(), i))
        .collect();
    let result = match DocumentKind::of_path(path) {
        Some(DocumentKind::Markdown) => return Ok(text.into()),
        Some(DocumentKind::CardDeck) => {
            let mut doc = card_deck::parse(text)?;
            // 完整页被手工改成草稿时仍有旧镜像。移走旧卡不能连带删除正在编写的页。
            if doc.cards.iter().any(|page| {
                old.contains_key(page.id.as_str())
                    && !index.contains_key(&page.id)
                    && card_deck::card_fields(page).is_none()
            }) {
                return Err(CommandError::validation(
                    "请先完成卡组草稿，再移动或清除这张卡片",
                ));
            }
            doc.cards
                .retain(|page| !old.contains_key(page.id.as_str()) || index.contains_key(&page.id));
            for card in cards
                .iter()
                .filter(|card| !old.contains_key(card.id.as_str()))
            {
                doc.cards.push(DeckCardPage {
                    id: card.id.clone(),
                    ..Default::default()
                });
            }
            for (position, page) in doc.cards.iter_mut().enumerate() {
                let Some(&idx) = index.get(&page.id) else {
                    continue;
                };
                let card = &mut cards[idx];
                if old
                    .get(page.id.as_str())
                    .is_none_or(|previous| *previous != card)
                {
                    if old.contains_key(page.id.as_str()) && card_deck::card_fields(page).is_none()
                    {
                        return Err(CommandError::validation(
                            "该卡组页面仍是草稿，请先保存完整内容",
                        ));
                    }
                    if !card_deck::is_supported_kind(&card.kind)
                        || !card.aliases.is_empty()
                        || !card.example.is_empty()
                    {
                        return Err(CommandError::validation(
                            "独立卡组只接受问答和填空，无法保留此卡片的附加字段",
                        ));
                    }
                    page.front.clone_from(&card.front);
                    page.kind.clone_from(&card.kind);
                    page.back.clone_from(&card.back);
                    page.detail.clone_from(&card.detail);
                    page.rubric.clone_from(&card.rubric_points);
                    page.archived = card.status == "archived";
                    page.trashed = card.status == "trashed";
                }
                card.position = position as i64;
            }
            let candidate = card_deck::serialize(&doc)?;
            card_deck::parse(&candidate)?;
            candidate
        }
        Some(DocumentKind::WordGroup) => {
            let mut doc = word_group::parse(text)?;
            if doc.words.iter().any(|page| {
                old.contains_key(page.id.as_str())
                    && !index.contains_key(&page.id)
                    && word_group::card_fields(page).is_none()
            }) {
                return Err(CommandError::validation("请先完成单词草稿，再清除这张卡片"));
            }
            doc.words
                .retain(|page| !old.contains_key(page.id.as_str()) || index.contains_key(&page.id));
            for (position, page) in doc.words.iter_mut().enumerate() {
                let Some(&idx) = index.get(&page.id) else {
                    continue;
                };
                let card = &mut cards[idx];
                page.archived = card.status == "archived";
                page.trashed = card.status == "trashed";
                card.position = position as i64;
            }
            let candidate = word_group::serialize(&doc)?;
            word_group::parse(&candidate)?;
            candidate
        }
        _ => return Err(CommandError::validation("文档类型不支持卡片编辑")),
    };
    if result.len() > 2 * 1024 * 1024 {
        return Err(CommandError::validation("结构化文档超过 2 MiB 限制"));
    }
    cards.sort_by_key(|card| card.position);
    Ok(result)
}
