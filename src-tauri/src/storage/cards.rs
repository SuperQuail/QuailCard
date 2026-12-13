//! .quailcard 卡片内存缓存与用例：加载、增删改与统计。
//!
//! 每篇笔记在 .quailcard/ 下有一个镜像 JSON 文件（卡片 + 调度 + 历史），
//! 打开 Vault 时全量加载进内存，单卡保存和批次编辑落盘成功后才发布新缓存
//! （磁盘布局与 IO 细节见 card_files 模块）。Vault 未打开时读操作返回
//! 空结果、写操作报错，与旧全局库行为对齐。

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::RwLock,
};

use super::{
    card_detach,
    card_files::{
        card_relative_path, cleanup_empty_parents, load_card_files, lock_write, persist_cards,
        remove_note_cards, require_root,
    },
    card_records::CardRecord,
    now_timestamp, Storage,
};
use crate::{
    error::CommandError,
    models::{CardInput, NoteCard},
};

/// 卡片内存缓存：BTreeMap 保证按笔记路径稳定遍历。
#[derive(Default)]
pub(crate) struct CardStore {
    pub(super) state: RwLock<CardState>,
}

/// 卡片缓存的全部可变状态；只在同步代码段内持锁。
#[derive(Default)]
pub(super) struct CardState {
    /// 当前 Vault 根目录，未打开时为 None。
    pub(super) root: Option<std::path::PathBuf>,
    /// note_path -> 卡片列表（按 position 升序）。
    pub(super) notes: BTreeMap<String, Vec<CardRecord>>,
    /// card_id -> note_path 反向索引。
    pub(super) card_note: HashMap<String, String>,
    /// idempotency_key -> card_id，保证复习提交幂等。
    pub(super) idempotency: HashMap<String, String>,
}

impl CardStore {
    /// 设置 Vault 根目录并全量加载 .quailcard 卡片文件。
    ///
    /// 重新扫描（外部修改检测）也走本方法：以磁盘为准整体替换内存。
    /// 加载前先接回从回收站还原的卡片、再清理超期隔离文件，保证还原的
    /// 卡片在同一轮打开中立即可见；两步都是尽力而为的维护操作。
    pub(crate) fn set_root(&self, root: &Path) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        card_detach::reattach_detached(root);
        card_detach::purge_detached(root);
        let mut fresh = CardState {
            root: Some(root.to_path_buf()),
            ..CardState::default()
        };
        load_card_files(root, &mut fresh)?;
        *state = fresh;
        Ok(())
    }

    /// 关闭当前 Vault，清空内存卡片缓存与根目录。
    pub(crate) fn clear_root(&self) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        *state = CardState::default();
        Ok(())
    }

    /// 新增由后端分配身份，更新只接受编辑时读取的单卡内容版本。
    pub(crate) fn save_card(
        &self,
        input: CardInput,
        expected_revision: Option<u64>,
    ) -> Result<NoteCard, CommandError> {
        validate_card_input(&input)?;
        let card_id = input
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        let now = now_timestamp();
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        // 普通保存不能移走另一文档的卡片，跨文档移动必须同时校验两边并迁移历史。
        if state
            .card_note
            .get(&card_id)
            .is_some_and(|owner| owner != &input.note_path)
        {
            return Err(CommandError::new(
                "CARD_DOCUMENT_MISMATCH",
                "卡片归属已变化，请重新读取卡片",
            ));
        }
        let note_card = {
            let mut cards = state
                .notes
                .get(&input.note_path)
                .cloned()
                .unwrap_or_default();
            let existing = cards.iter().position(|card| card.id == card_id);
            // 必须在同一把写锁内比对旧记录并落盘，已删除的身份不能退化为新增。
            if let Some(index) = existing {
                let old = &cards[index];
                if old.status == "trashed" {
                    return Err(CommandError::validation("请先从回收站恢复卡片，再修改内容"));
                }
                if input.id.is_none()
                    || expected_revision != Some(super::card_edits::card_revision(old))
                {
                    return Err(CommandError::new(
                        "CARD_REVISION_CONFLICT",
                        "卡片已变更或缺少内容版本，请重新读取卡片后再编辑",
                    ));
                }
            } else if input.id.is_some() || expected_revision.is_some() {
                return Err(CommandError::new(
                    "CARD_NOT_FOUND",
                    "卡片不存在，请重新读取卡片",
                ));
            }
            let record = CardRecord {
                id: card_id.clone(),
                status: existing
                    .map(|index| cards[index].status.clone())
                    .unwrap_or_else(|| "active".into()),
                kind: input.kind.clone(),
                front: input.front.trim().to_string(),
                back: input.back.trim().to_string(),
                detail: input.detail.clone().unwrap_or_default(),
                example: input.example.clone().unwrap_or_default(),
                source_ref: input
                    .source_ref
                    .clone()
                    .or_else(|| existing.map(|index| cards[index].source_ref.clone()))
                    .unwrap_or_default(),
                source: {
                    let previous = existing.and_then(|index| cards[index].source.as_ref());
                    let mut source = input.source.as_ref().or(previous).cloned();
                    if source.as_ref() != previous {
                        if let Some(anchor) = source.as_mut() {
                            super::card_sources::capture_manual(&root, &input.note_path, anchor)?;
                        }
                    }
                    source
                },
                original_source: existing
                    .filter(|_| input.source.is_none())
                    .and_then(|index| cards[index].original_source.clone()),
                aliases: input.aliases.clone(),
                rubric_points: input.rubric.clone(),
                position: existing
                    .map(|index| cards[index].position)
                    .unwrap_or_else(|| {
                        cards.iter().map(|card| card.position).max().unwrap_or(-1) + 1
                    }),
                created_at: existing.map(|index| cards[index].created_at).unwrap_or(now),
                updated_at: now,
                review: existing
                    .map(|index| cards[index].review.clone())
                    .unwrap_or_default(),
                history: existing
                    .map(|index| cards[index].history.clone())
                    .unwrap_or_default(),
            };
            let note_card = record.to_note_card(&input.note_path);
            match existing {
                Some(index) => cards[index] = record,
                None => cards.push(record),
            }
            cards.sort_by_key(|card| card.position);
            // 先落盘再发布缓存，失败时编辑器可以安全重试。
            persist_cards(&root, &input.note_path, &cards)?;
            state.notes.insert(input.note_path.clone(), cards);
            note_card
        };
        state.card_note.insert(card_id, input.note_path.clone());
        Ok(note_card)
    }

    /// 重命名笔记/文件夹后同步移动镜像卡片文件并更新索引。
    pub(crate) fn rename_note_paths(
        &self,
        old_prefix: &str,
        new_prefix: &str,
    ) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        let child_prefix = format!("{old_prefix}/");
        let affected: Vec<String> = state
            .notes
            .keys()
            .filter(|key| key.as_str() == old_prefix || key.starts_with(&child_prefix))
            .cloned()
            .collect();
        for key in affected {
            let new_key = if key == old_prefix {
                new_prefix.to_string()
            } else {
                format!("{new_prefix}/{}", &key[old_prefix.len() + 1..])
            };
            let cards = state.notes.get(&key).cloned().unwrap_or_default();
            let source = root.join(card_relative_path(&key)?);
            // 镜像信封内的 notePath 也必须改写，否则重扫后卡片会回到旧笔记。
            persist_cards(&root, &new_key, &cards)?;
            if source.exists() {
                std::fs::remove_file(&source)?;
                cleanup_empty_parents(&root, Some(source.as_path()));
            }
            state.notes.remove(&key);
            state.notes.insert(new_key.clone(), cards);
            for note in state.card_note.values_mut() {
                if *note == key {
                    *note = new_key.clone();
                }
            }
        }
        Ok(())
    }

    /// 正文里的双链被改写后，按平移量修正卡片来源锚点。
    ///
    /// 契约：完全位于改写点之前的锚点不动；之后的按累计差值平移；
    /// 与改写区间（含上下文窗口）相交的锚点保持原样——宁可让前端显示
    /// "来源已失效"，也绝不猜测新位置，避免复习题指向错误句子。
    pub(crate) fn shift_card_sources(
        &self,
        note_path: &str,
        edits: &[super::links::Edit],
    ) -> Result<(), CommandError> {
        if edits.is_empty() {
            return Ok(());
        }
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        let Some(mut cards) = state.notes.get(note_path).cloned() else {
            return Ok(());
        };
        let mut changed = false;
        for record in &mut cards {
            let Some(source) = record.source.as_mut() else {
                continue;
            };
            let prefix_len = source.prefix.encode_utf16().count();
            let suffix_len = source.suffix.encode_utf16().count();
            let start = source.from.saturating_sub(prefix_len);
            let end = source.to + suffix_len;
            let Some(delta) = shift_for_span(edits, start, end) else {
                continue;
            };
            if delta == 0 {
                continue;
            }
            source.from = adjust(source.from, delta);
            source.to = adjust(source.to, delta);
            changed = true;
        }
        if changed {
            persist_cards(&root, note_path, &cards)?;
            state.notes.insert(note_path.to_string(), cards);
        }
        Ok(())
    }

    /// 删除单篇笔记的全部卡片及镜像文件。
    pub(crate) fn delete_note_paths(&self, note_path: &str) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        remove_note_cards(&mut state, note_path, &root)
    }

    /// 删除文件夹前缀下全部笔记的卡片及镜像文件。
    pub(crate) fn delete_folder_paths(&self, prefix: &str) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        let child_prefix = format!("{prefix}/");
        let affected: Vec<String> = state
            .notes
            .keys()
            .filter(|key| key.as_str() == prefix || key.starts_with(&child_prefix))
            .cloned()
            .collect();
        for key in affected {
            remove_note_cards(&mut state, &key, &root)?;
        }
        Ok(())
    }

    /// 分离单篇笔记的全部卡片：移出内存索引并把镜像文件挪进隔离区。
    ///
    /// 与 delete_note_paths 对应，区别只是不销毁数据：卡片文件路径与复习
    /// 历史原样保留，笔记从回收站还原后由 set_root 自动接回。
    pub(crate) fn detach_note_paths(&self, note_path: &str) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        card_detach::detach_note(&mut state, note_path, &root)
    }

    /// 分离文件夹前缀下全部笔记的卡片；前缀匹配规则与 delete_folder_paths 一致。
    pub(crate) fn detach_folder_paths(&self, prefix: &str) -> Result<(), CommandError> {
        let mut state = lock_write(&self.state)?;
        let root = require_root(&state)?;
        let child_prefix = format!("{prefix}/");
        let affected: Vec<String> = state
            .notes
            .keys()
            .filter(|key| key.as_str() == prefix || key.starts_with(&child_prefix))
            .cloned()
            .collect();
        for key in affected {
            card_detach::detach_note(&mut state, &key, &root)?;
        }
        Ok(())
    }

    /// 统计每篇笔记的卡片数与到期数（供笔记列表使用）。
    pub(super) fn note_counts(&self, now: i64) -> HashMap<String, (i64, i64)> {
        let Ok(state) = self.state.read() else {
            return HashMap::new();
        };
        state
            .notes
            .iter()
            .map(|(note_path, cards)| {
                let due = cards
                    .iter()
                    .filter(|card| card.status == "active" && card.review.due_at <= now)
                    .count() as i64;
                let visible = cards
                    .iter()
                    .filter(|card| matches!(card.status.as_str(), "active" | "suspended"))
                    .count();
                (note_path.clone(), (visible as i64, due))
            })
            .collect()
    }

    /// 克隆全部卡片快照（复习队列、搜索与统计的读取基础）。
    pub(super) fn snapshot_cards(&self) -> Vec<(String, CardRecord)> {
        let Ok(state) = self.state.read() else {
            return Vec::new();
        };
        state
            .notes
            .iter()
            .flat_map(|(note_path, cards)| {
                cards
                    .iter()
                    .map(|card| (note_path.clone(), card.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// 读取指定笔记的全部卡片。
    pub(super) fn cards_of(&self, note_path: &str) -> Vec<CardRecord> {
        let Ok(state) = self.state.read() else {
            return Vec::new();
        };
        state.notes.get(note_path).cloned().unwrap_or_default()
    }

    /// 返回当前 Vault 的卡片数据目录；未打开 Vault 时为 None。
    pub(super) fn cards_dir(&self) -> Option<std::path::PathBuf> {
        self.state
            .read()
            .ok()
            .and_then(|state| state.root.clone())
            .map(|root| root.join(super::card_files::CARDS_DIR_NAME))
    }
}

/// 计算一段区间（锚点连同上下文）在改写后需要平移的 UTF-16 差值。
///
/// 返回 None 表示区间与某次改写相交，调用方应保持锚点原样；
/// 返回 Some(0) 表示区间整体在改写点之前，无需调整。
fn shift_for_span(edits: &[super::links::Edit], start: usize, end: usize) -> Option<isize> {
    let mut delta: isize = 0;
    for edit in edits {
        let removed = edit.to.saturating_sub(edit.from);
        let shift = edit.new_len as isize - removed as isize;
        if end <= edit.from {
            break;
        }
        if start >= edit.to {
            delta += shift;
            continue;
        }
        return None;
    }
    Some(delta)
}

/// 按 UTF-16 差值平移偏移；负增量不应把偏移压到 0 以下。
fn adjust(offset: usize, delta: isize) -> usize {
    if delta >= 0 {
        offset + delta as usize
    } else {
        offset.saturating_sub(delta.unsigned_abs())
    }
}

impl Storage {
    /// 正文里的双链被改写后平移卡片来源锚点；卡片属派生数据，失败只影响定位提示。
    pub(crate) async fn shift_card_sources(
        &self,
        note_path: &str,
        edits: &[super::links::Edit],
    ) -> Result<(), CommandError> {
        self.inner.cards.shift_card_sources(note_path, edits)
    }

    /// 查询指定笔记的全部卡片及调度状态。
    pub async fn list_note_cards(&self, note_path: &str) -> Result<Vec<NoteCard>, CommandError> {
        Ok(self
            .inner
            .cards
            .cards_of(note_path)
            .iter()
            .filter(|card| matches!(card.status.as_str(), "active" | "suspended"))
            .map(|card| card.to_note_card(note_path))
            .collect())
    }

    /// 新增夹具沿用无版本调用，经过与桌面相同的身份校验。
    #[cfg(test)]
    pub async fn save_card(&self, input: CardInput) -> Result<NoteCard, CommandError> {
        self.save_card_with_revision(input, None).await
    }

    /// 桌面与 MCP 共用保存入口，版本必须来自调用者打开的快照。
    pub async fn save_card_with_revision(
        &self,
        input: CardInput,
        expected_revision: Option<u64>,
    ) -> Result<NoteCard, CommandError> {
        self.inner.cards.save_card(input, expected_revision)
    }

    /// 兼容旧版面板的单卡确认操作，统一移到可恢复的回收站。
    pub async fn delete_card(&self, card_id: &str) -> Result<(), CommandError> {
        let path = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储暂时不可用"))?
            .card_note
            .get(card_id)
            .cloned()
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
        self.card_tool(
            "delete_card",
            &serde_json::json!({
                "path":path,"cardId":card_id,"confirmDelete":true
            }),
            &[],
        )?;
        Ok(())
    }
}

/// 校验单张卡片的通用约束（放行 vocabulary / qa / cloze；填空卡答案内嵌于正面，允许背面解析为空）。
pub(super) fn validate_card_input(input: &CardInput) -> Result<(), CommandError> {
    if !matches!(input.kind.as_str(), "vocabulary" | "qa" | "cloze") {
        return Err(CommandError::validation("卡片类型无效"));
    }
    if input.note_path.trim().is_empty() || input.note_path.chars().count() > 512 {
        return Err(CommandError::validation("笔记路径无效"));
    }
    let front = input.front.trim();
    let back = input.back.trim();
    if front.is_empty() || front.chars().count() > 2000 {
        return Err(CommandError::validation("卡片正面长度必须为 1-2000 个字符"));
    }
    if input.kind == "cloze" {
        if !crate::card_deck::has_cloze_blank(front) {
            return Err(CommandError::validation(
                "填空卡正面至少需要一处 {{c1::关键词}} 填空",
            ));
        }
        if back.chars().count() > 8000 {
            return Err(CommandError::validation("卡片解析长度不能超过 8000 个字符"));
        }
    } else if back.is_empty() || back.chars().count() > 8000 {
        return Err(CommandError::validation("卡片背面长度必须为 1-8000 个字符"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "cards_tests.rs"]
mod tests;
