//! 扫描和保存回调都可能早于最近一次批量事务。只在卡片写锁内读取事实文档，
//! 直到镜像与搜索索引都已发布才释放锁。此处不能反向获取事务的路径锁。

use std::path::Path;

use super::{build_entry, Storage};
use crate::{
    card_deck,
    error::CommandError,
    storage::{
        card_decks,
        card_files::{lock_write, require_root},
        cards::CardState,
        word_groups,
    },
    vaultfs::{documents::DocumentKind, VaultState},
    word_group,
};

/// 普通笔记仍使用扫描正文，避免在卡片锁内重新读取和解析 Markdown。
pub(super) fn is_structured(path: &str) -> bool {
    DocumentKind::of_path(path).is_some_and(|kind| !kind.is_markdown())
}

/// 使用卡片缓存对应的根目录，所有文档读取沿用 Vault 沙箱。
fn reader(root: &Path) -> Result<VaultState, CommandError> {
    let vault = VaultState::new();
    vault.set_root(root.to_owned())?;
    Ok(vault)
}

/// 秒级修改时间无法区分同秒替换。仅无实体文件的单元测试允许使用虚拟正文。
fn latest(vault: &VaultState, path: &str) -> Result<Option<(String, i64)>, CommandError> {
    #[cfg(test)]
    if !vault.safe_path(path)?.try_exists()? {
        return Ok(None);
    }
    vault.read_note(path).map(Some)
}

impl Storage {
    /// 先加载镜像，再以同一份锁内正文生成卡片与索引，避免旧扫描覆盖事务结果。
    pub(super) fn reload_documents(
        &self,
        root: &Path,
        files: &[(String, String, i64)],
    ) -> Result<(), CommandError> {
        self.inner.cards.set_root(root)?;
        if !files.iter().any(|(path, ..)| is_structured(path)) {
            self.inner.notes.rebuild(files);
            return Ok(());
        }
        let mut entries = Vec::with_capacity(files.len());
        for (path, text, mtime) in files {
            if !is_structured(path) {
                entries.push(build_entry(path, text, *mtime));
            }
        }
        let mut state = lock_write(&self.inner.cards.state)?;
        if require_root(&state)? != root {
            return Err(CommandError::new(
                "VAULT_CHANGED",
                "知识库已切换，请重新扫描",
            ));
        }
        let vault = reader(root)?;
        // 保持原先单词组优先的跨文档 id 冲突处理顺序。
        for kind in [DocumentKind::WordGroup, DocumentKind::CardDeck] {
            for (path, snapshot, time) in files {
                if DocumentKind::of_path(path) != Some(kind) {
                    continue;
                }
                let disk = match latest(&vault, path) {
                    Ok(value) => value,
                    Err(error) => {
                        eprintln!("DOCUMENT_READ_SKIP(detail): {error} path={path}");
                        continue;
                    }
                };
                let (text, mtime) = disk.as_ref().map_or((snapshot, *time), |(s, t)| (s, *t));
                entries.push(build_entry(path, text, mtime));
                let result = match kind {
                    DocumentKind::WordGroup => word_group::parse(text)
                        .and_then(|doc| word_groups::materialize(&mut state, root, path, &doc)),
                    DocumentKind::CardDeck => card_deck::parse(text)
                        .and_then(|doc| card_decks::materialize(&mut state, root, path, &doc)),
                    DocumentKind::Markdown => continue,
                };
                if let Err(error) = result {
                    eprintln!("DOCUMENT_RECONCILE_SKIP(detail): {error} path={path}");
                }
            }
        }
        self.inner.notes.replace(entries);
        Ok(())
    }

    /// 保存后的索引通知可能延迟到达，不能把事务已更新的搜索结果改回旧正文。
    pub(super) fn index_structured_document(
        &self,
        path: &str,
        content: &str,
        mtime: i64,
    ) -> Result<(), CommandError> {
        let state = lock_write(&self.inner.cards.state)?;
        let vault = reader(&require_root(&state)?)?;
        match latest(&vault, path)? {
            Some((text, time)) => self.inner.notes.upsert(path, &text, time),
            None => self.inner.notes.upsert(path, content, mtime),
        }
        Ok(())
    }

    /// 索引通知和卡片同步之间仍可提交事务，故同步时独立核对磁盘，读取失败不动镜像。
    pub(in crate::storage) fn sync_structured_cards<D>(
        &self,
        path: &str,
        snapshot: &D,
        parse: fn(&str) -> Result<D, CommandError>,
        materialize: fn(&mut CardState, &Path, &str, &D) -> Result<bool, CommandError>,
    ) -> Result<bool, CommandError> {
        let mut state = lock_write(&self.inner.cards.state)?;
        let root = require_root(&state)?;
        let vault = reader(&root)?;
        let Some((text, mtime)) = latest(&vault, path)? else {
            return materialize(&mut state, &root, path, snapshot);
        };
        self.inner.notes.upsert(path, &text, mtime);
        materialize(&mut state, &root, path, &parse(&text)?)
    }
}
