//! 结构化文档的撤销日志只记本次隐藏的页，不保存或回放调度与答题记录。
use crate::{
    agent_models::AgentChange,
    error::CommandError,
    storage::{
        card_files::{card_relative_path, lock_write, persist_cards, require_root},
        card_records::NoteCardsFile,
        cards::CardStore,
        envelope,
    },
    vaultfs::{documents::DocumentKind, VaultState},
};
use std::collections::BTreeMap;

pub(super) type Snapshot = BTreeMap<String, Transition>;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Transition {
    before: String,
    after: String,
}

/// 两种格式均以实际页面身份匹配，包含草稿页，忽略顺序和题面变化。
fn pages(kind: DocumentKind, text: &str) -> Result<BTreeMap<String, (bool, bool)>, CommandError> {
    Ok(match kind {
        DocumentKind::WordGroup => crate::word_group::parse(text)?
            .words
            .into_iter()
            .map(|page| (page.id, (page.archived, page.trashed)))
            .collect(),
        DocumentKind::CardDeck => crate::card_deck::parse(text)?
            .cards
            .into_iter()
            .map(|page| (page.id, (page.archived, page.trashed)))
            .collect(),
        DocumentKind::Markdown => BTreeMap::new(),
    })
}

/// 路径锁内、正文写入前从写透镜像取得实际状态。缺少标记不能推断原卡为 active。
pub(super) fn capture(vault: &VaultState, change: &AgentChange) -> Result<Snapshot, CommandError> {
    let mut snapshot = Snapshot::new();
    let (Some(kind @ (DocumentKind::WordGroup | DocumentKind::CardDeck)), Some(before)) = (
        DocumentKind::of_path(&change.path),
        change.before.as_deref(),
    ) else {
        return Ok(snapshot);
    };
    let mut hidden = pages(kind, &change.after)?;
    hidden.retain(|_, flags| flags.0 || flags.1);
    if hidden.is_empty() {
        return Ok(snapshot);
    }
    let original = pages(kind, before)?;
    hidden.retain(|id, flags| original.get(id).is_some_and(|old| old != flags));
    if hidden.is_empty() {
        return Ok(snapshot);
    }

    let relative = card_relative_path(&change.path)?;
    let path = vault.safe_path(&relative.to_string_lossy().replace('\\', "/"))?;
    let Some(file) = envelope::load_json::<NoteCardsFile>(&path, &super::CORRUPT)? else {
        return Ok(snapshot);
    };
    if !file.note_path.is_empty() && file.note_path != change.path {
        return Ok(snapshot);
    }
    for card in file.cards {
        let Some(&(archived, trashed)) = hidden.get(&card.id) else {
            continue;
        };
        let mut after = card.status.clone();
        crate::structured_update::reconcile_status(&mut after, archived, trashed);
        if after != card.status {
            snapshot.insert(
                card.id,
                Transition {
                    before: card.status,
                    after,
                },
            );
        }
    }
    Ok(snapshot)
}

/// 先写卡片再恢复正文，失败时回滚镜像。中断时旧正文的隐藏标记仍能重新对账。
pub(super) fn restore(
    vault: &VaultState,
    store: &CardStore,
    path: &str,
    snapshot: &Snapshot,
    restore_document: impl FnOnce() -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    let mut state = lock_write(&store.state)?;
    let root = require_root(&state)?;
    if vault.root()? != Some(root.canonicalize()?) {
        return Err(CommandError::new(
            "AGENT_UNDO_CONFLICT",
            "知识库已切换，请重新读取文档",
        ));
    }
    let Some(cards) = state.notes.get_mut(path) else {
        return restore_document();
    };
    let mut next = cards.clone();
    let mut changed = false;
    for card in &mut next {
        if let Some(status) = snapshot.get(&card.id) {
            if card.status == status.after {
                card.status.clone_from(&status.before);
                changed = true;
            }
        }
    }
    if !changed {
        return restore_document();
    }
    persist_cards(&root, path, &next)?;
    if let Err(error) = restore_document() {
        persist_cards(&root, path, cards)?;
        return Err(error);
    }
    *cards = next;
    Ok(())
}
