//! .quailcard 镜像卡片文件的磁盘布局与 IO 辅助。
//!
//! 职责边界：本模块只负责卡片文件在磁盘上的定位、加载、原子写透与
//! 目录清理；内存缓存结构（CardStore/CardState）见 cards 模块。

use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

use super::{
    card_detach::is_detached_relative,
    card_records::{CardRecord, NoteCardsFile},
    cards::CardState,
    envelope::{self, CorruptPolicy},
};
use crate::{
    error::CommandError,
    vaultfs::documents::{CARD_DECK_EXTENSION, MARKDOWN_EXTENSION, WORD_GROUP_EXTENSION},
};

#[cfg(test)]
#[path = "card_files_video_tests.rs"]
mod video_tests;

#[cfg(test)]
#[path = "card_files_word_group_tests.rs"]
mod word_group_tests;

/// Vault 内保留的数据目录名，与附件配置共用。
pub(crate) const CARDS_DIR_NAME: &str = ".quailcard";

/// 单词组卡片在 .quailcard 内的命名空间，与 Markdown 卡片目录树互不重叠。
///
/// Markdown 保持 .quailcard/<去 .md>.json；单词组放到
/// .quailcard/wordgroups/<去 .qword>.json（保留子目录），隔离区因此自动是
/// .quailcard/.detached/wordgroups/...。
pub(crate) const WORD_GROUPS_DIR_NAME: &str = "wordgroups";

/// 独立卡组（.qdeck）卡片在 .quailcard 内的独立命名空间。
pub(crate) const CARD_DECKS_DIR_NAME: &str = "decks";

/// 卡片文件损坏时直接拒开，绝不自动重置（不可再生数据）。
const CARDS_CORRUPT: CorruptPolicy = CorruptPolicy::Reject {
    code: "CARD_FILE_CORRUPT",
    message: "卡片文件已损坏，为防止数据丢失已停止加载，请手动处理后重试",
};

/// 递归加载 .quailcard 下全部卡片文件到内存状态。
pub(super) fn load_card_files(root: &Path, state: &mut CardState) -> Result<(), CommandError> {
    let cards_dir = root.join(CARDS_DIR_NAME);
    if !cards_dir.is_dir() {
        return Ok(());
    }
    let mut stack = vec![cards_dir.clone()];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                if directory == cards_dir.join("agent")
                    && entry.file_name().to_string_lossy().starts_with('.')
                {
                    continue;
                }
                stack.push(path);
                continue;
            }
            let relative = match path.strip_prefix(&cards_dir) {
                Ok(relative) => relative.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            // 隔离区是被删除笔记的卡片备份，不属于 active 数据，加载时必须跳过。
            if is_detached_relative(&relative) {
                continue;
            }
            // 顶层 config.json 是附件目录配置，不属于卡片数据。
            if relative == "config.json"
                || relative.starts_with("agent/.")
                || !relative.to_lowercase().ends_with(".json")
                || is_video_internal_file(root, &path, &relative)
            {
                continue;
            }
            let Some(file) = envelope::load_json::<NoteCardsFile>(&path, &CARDS_CORRUPT)? else {
                continue;
            };
            let note_path = if file.note_path.trim().is_empty() {
                derive_note_path(&relative)
            } else {
                file.note_path
            };
            for card in file.cards {
                state.card_note.insert(card.id.clone(), note_path.clone());
                for record in &card.history {
                    state
                        .idempotency
                        .insert(record.idempotency_key.clone(), card.id.clone());
                }
                state.notes.entry(note_path.clone()).or_default().push(card);
            }
        }
    }
    for cards in state.notes.values_mut() {
        cards.sort_by_key(|card| card.position);
    }
    Ok(())
}

/// 识别视频存储的固定布局；不能排除整个 video 目录，否则会隐藏同名笔记卡片。
fn is_video_internal_file(root: &Path, path: &Path, relative: &str) -> bool {
    let parts: Vec<_> = relative.split('/').collect();
    let reserved = match parts.as_slice() {
        ["video", "tasks", id, "task.json" | "transcript.json"] => {
            uuid::Uuid::parse_str(id).is_ok()
        }
        ["video", "pages", name] => name
            .strip_suffix(".json")
            .and_then(|name| name.rsplit_once('-'))
            .is_some_and(|(key, cid)| !key.is_empty() && cid.parse::<u64>().is_ok()),
        _ => false,
    };
    if !reserved || root.join(derive_note_path(relative)).is_file() {
        return false;
    }
    // 同名旧卡片可能已没有源笔记，仍按 cards 字段识别并保留严格的损坏保护。
    let is_card = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value| value.get("cards").is_some());
    !is_card
}

/// 从镜像文件相对路径推导笔记路径（词.json -> 词.md，wordgroups/词.json -> 词.qword）。
///
/// 前缀回推是隔离区接回与旧文件缺 notePath 时的兜底；正常文件以信封内
/// 的 notePath 为权威，不受同名目录歧义影响。
pub(super) fn derive_note_path(relative: &str) -> String {
    let trimmed = relative.trim_end_matches(".json");
    if let Some(rest) = trimmed.strip_prefix(&format!("{WORD_GROUPS_DIR_NAME}/")) {
        return format!("{rest}{WORD_GROUP_EXTENSION}");
    }
    if let Some(rest) = trimmed.strip_prefix(&format!("{CARD_DECKS_DIR_NAME}/")) {
        return format!("{rest}{CARD_DECK_EXTENSION}");
    }
    format!("{trimmed}.md")
}

/// 计算笔记路径对应的镜像卡片文件相对路径。
///
/// 单词组写入 wordgroups/、独立卡组写入 decks/，Markdown 保持原来的镜像目录树。
pub(super) fn card_relative_path(note_path: &str) -> Result<PathBuf, CommandError> {
    let sanitized = crate::vaultfs::sanitize_relative(note_path)?;
    let name = sanitized.to_string_lossy().to_string();
    // 小写副本只用于扩展名判定；截断量按 ASCII 扩展名的字节长度计算。
    let lower = name.to_lowercase();
    if lower.ends_with(WORD_GROUP_EXTENSION) {
        let stem = &name[..name.len() - WORD_GROUP_EXTENSION.len()];
        return Ok(Path::new(CARDS_DIR_NAME)
            .join(WORD_GROUPS_DIR_NAME)
            .join(format!("{stem}.json")));
    }
    if lower.ends_with(CARD_DECK_EXTENSION) {
        let stem = &name[..name.len() - CARD_DECK_EXTENSION.len()];
        return Ok(Path::new(CARDS_DIR_NAME)
            .join(CARD_DECKS_DIR_NAME)
            .join(format!("{stem}.json")));
    }
    let mut name = name;
    if lower.ends_with(MARKDOWN_EXTENSION) {
        name.truncate(name.len() - MARKDOWN_EXTENSION.len());
    }
    name.push_str(".json");
    Ok(Path::new(CARDS_DIR_NAME).join(name))
}

/// 把单篇笔记的卡片列表原子写透磁盘；清空时移除文件。
pub(super) fn persist_cards(
    root: &Path,
    note_path: &str,
    cards: &[CardRecord],
) -> Result<(), CommandError> {
    let path = root.join(card_relative_path(note_path)?);
    ensure_card_path_in_vault(root, &path)?;
    if cards.is_empty() {
        if path.exists() {
            std::fs::remove_file(&path)?;
            cleanup_empty_parents(root, Some(path.as_path()));
        }
        return Ok(());
    }
    envelope::save_json(
        &path,
        &NoteCardsFile {
            format_version: envelope::CURRENT_FORMAT_VERSION,
            note_path: note_path.to_string(),
            cards: cards.to_vec(),
        },
    )
}

/// 原子写之前校验已有目标或最近祖先，拒绝数据目录符号链接把写入导向 Vault 外。
fn ensure_card_path_in_vault(root: &Path, path: &Path) -> Result<(), CommandError> {
    let root = root.canonicalize()?;
    let ancestor = path
        .ancestors()
        .find(|candidate| candidate.exists())
        .ok_or_else(|| CommandError::validation("卡片路径无效"))?;
    if !ancestor.canonicalize()?.starts_with(&root) {
        return Err(CommandError::validation("卡片路径超出 Vault 范围"));
    }
    Ok(())
}

/// 从笔记卡片列表移除单张卡片并同步磁盘与索引。
pub(super) fn remove_card_from_note(
    state: &mut CardState,
    note_path: &str,
    card_id: &str,
    root: &Path,
) -> Result<(), CommandError> {
    let Some(cards) = state.notes.get_mut(note_path) else {
        return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
    };
    let before = cards.len();
    cards.retain(|card| card.id != card_id);
    if cards.len() == before {
        return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
    }
    let remaining = if cards.is_empty() {
        state.notes.remove(note_path);
        Vec::new()
    } else {
        cards.clone()
    };
    persist_cards(root, note_path, &remaining)?;
    Ok(())
}

/// 移除一篇笔记的全部卡片、镜像文件与索引项。
pub(super) fn remove_note_cards(
    state: &mut CardState,
    note_path: &str,
    root: &Path,
) -> Result<(), CommandError> {
    let Some(cards) = state.notes.remove(note_path) else {
        return Ok(());
    };
    for card in &cards {
        state.card_note.remove(&card.id);
        state.idempotency.retain(|_, id| id != &card.id);
    }
    let path = root.join(card_relative_path(note_path)?);
    if path.exists() {
        std::fs::remove_file(&path)?;
        cleanup_empty_parents(root, Some(path.as_path()));
    }
    Ok(())
}

/// 尽力清理移动/删除后留下的空镜像目录，直到 .quailcard 根为止。
///
/// 契约：`start` 传**被删除文件的路径**（不是它的父目录）——函数内部从
/// `start.parent()` 开始向上删，传父目录会漏掉最内层空目录。
pub(super) fn cleanup_empty_parents(root: &Path, start: Option<&Path>) {
    let mut current = match start.and_then(Path::parent) {
        Some(parent) => parent.to_path_buf(),
        None => return,
    };
    let boundary = root.join(CARDS_DIR_NAME);
    while current.starts_with(&boundary) && current != boundary {
        if std::fs::remove_dir(&current).is_err() {
            break;
        }
        if !current.pop() {
            break;
        }
    }
}

/// 要求 Vault 已打开，否则返回统一错误。
pub(super) fn require_root(state: &CardState) -> Result<PathBuf, CommandError> {
    state
        .root
        .clone()
        .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先选择 Vault 文件夹"))
}

/// 获取写锁；中毒时视为内部错误。
pub(super) fn lock_write<T>(
    lock: &RwLock<T>,
) -> Result<std::sync::RwLockWriteGuard<'_, T>, CommandError> {
    lock.write()
        .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储状态锁失效"))
}
