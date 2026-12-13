use super::{AgentFiles, CORRUPT};
use crate::storage::cards::CardStore;
use crate::storage::envelope;
use crate::{agent_models::AgentChange, error::CommandError};
use sha2::{Digest, Sha256};

#[path = "agent_page_status.rs"]
mod page_status;

/// 状态快照仅随写前日志保存，保持对外变更回执及旧日志兼容。
#[derive(serde::Serialize, serde::Deserialize)]
struct ChangeRecord {
    #[serde(flatten)]
    change: AgentChange,
    #[serde(
        default,
        rename = "pageStatuses",
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    statuses: page_status::Snapshot,
}

/// 哈希比较真实 UTF-8 字节，不能用秒级修改时间代替版本。
pub(super) fn hash(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

impl AgentFiles {
    /// 先写恢复日志再原子写笔记，重复调用只返回已确认的操作。
    /// 写入前将 `\r\n` 归一化为 `\n`，与桌面编辑器保持一致，避免跨端哈希漂移。
    pub(super) fn apply_change(
        &self,
        id: &str,
        path: &str,
        content: &str,
        expected: Option<&str>,
    ) -> Result<AgentChange, CommandError> {
        self.write_change(id, path, content, expected, Some(256 * 1024))
    }

    /// 后端整理的整篇笔记与大文档读取使用同一容量；模型写入工具仍走普通限制。
    pub(super) fn apply_study_change(
        &self,
        id: &str,
        path: &str,
        content: &str,
        expected: Option<&str>,
    ) -> Result<AgentChange, CommandError> {
        let name = path
            .strip_prefix("学习笔记/")
            .ok_or_else(super::study::conflict)?;
        if !name.ends_with(".md") || name.contains(['/', '\\']) {
            return Err(super::study::conflict());
        }
        self.write_change(id, path, content, expected, None)
    }

    /// 所有入口均使用同一套沙箱、版本检查、写前日志和回滚逻辑。手改笔记保留原换行。
    fn write_change(
        &self,
        id: &str,
        path: &str,
        content: &str,
        expected: Option<&str>,
        tool_limit: Option<usize>,
    ) -> Result<AgentChange, CommandError> {
        let normalized_owned;
        let content = if tool_limit.is_some() && content.contains('\r') {
            normalized_owned = content.replace("\r\n", "\n");
            normalized_owned.as_str()
        } else {
            content
        };
        // 锁键取净化后的规范路径：别名写法不能落到两把锁上。
        // 顺序契约：这里只取路径锁，绝不再取 SESSION_WRITE（见 agent_path_locks）。
        let key = crate::vaultfs::sanitize_agent_document(path)?;
        let max_bytes = match crate::vaultfs::documents::DocumentKind::of_path(&key) {
            Some(
                crate::vaultfs::documents::DocumentKind::WordGroup
                | crate::vaultfs::documents::DocumentKind::CardDeck,
            ) => 2 * 1024 * 1024,
            _ => tool_limit.unwrap_or(super::documents::MAX_RANGE_READ_BYTES as usize),
        };
        if content.len() > max_bytes {
            return Err(CommandError::validation(format!(
                "单次文档内容不能超过 {} KiB",
                max_bytes / 1024
            )));
        }
        // 单词组与独立卡组均为结构化文件：非法 JSON 或越界字段一律在写盘前拒绝，
        // 否则 agent 会把坏文件留在知识库里，卡片也同步不出来。
        match crate::vaultfs::documents::DocumentKind::of_path(&key) {
            Some(crate::vaultfs::documents::DocumentKind::WordGroup) => {
                crate::word_group::parse(content)?;
            }
            Some(crate::vaultfs::documents::DocumentKind::CardDeck) => {
                crate::card_deck::parse(content)?;
            }
            _ => {}
        }
        let lock = super::path_locks::lock(&key)?;
        let _guard = super::path_locks::enter(&lock);
        let target = self.vault.agent_document_path(&key)?;
        let record = self.record_path("changes", id)?;
        if let Some(log) = envelope::load_json::<ChangeRecord>(&record, &CORRUPT)? {
            return Ok(self.reconcile(log)?.change);
        }
        let before = match std::fs::read_to_string(&target) {
            Ok(content) => Some(content),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if before.as_deref().map(hash).as_deref() != expected {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "笔记已变化或同名文件已存在，请重新读取后再修改",
            ));
        }
        let change = AgentChange {
            format_version: 1,
            id: id.into(),
            path: key,
            before_hash: before.as_deref().map(hash),
            after_hash: hash(content),
            before,
            after: content.into(),
            state: "pending".into(),
        };
        let statuses = page_status::capture(&self.vault, &change)?;
        let mut log = ChangeRecord { change, statuses };
        envelope::save_json(&record, &log)?;
        // 日志保存后再检查一次，缩小外部编辑竞争窗口。
        let current = std::fs::read_to_string(&target).ok();
        if current.as_deref().map(hash) != log.change.before_hash {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "笔记在写入前发生变化，已停止修改",
            ));
        }
        envelope::write_atomic(&target, content.as_bytes())?;
        log.change.state = "applied".into();
        envelope::save_json(&record, &log)?;
        Ok(log.change)
    }

    /// 崩溃恢复只核对文件，不自动重放待执行写入。
    fn reconcile(&self, mut log: ChangeRecord) -> Result<ChangeRecord, CommandError> {
        let change = &mut log.change;
        if change.state == "pending" || change.state == "undoing" {
            let target = self.vault.agent_document_path(&change.path)?;
            let current = std::fs::read_to_string(target).ok().as_deref().map(hash);
            change.state = if current.as_deref() == Some(&change.after_hash) {
                "applied"
            } else if current == change.before_hash {
                if change.state == "undoing" {
                    "undone"
                } else {
                    "notApplied"
                }
            } else {
                "conflict"
            }
            .into();
            envelope::save_json(&self.record_path("changes", &change.id)?, &log)?;
        }
        Ok(log)
    }

    /// 恢复未完成日志时一并保留内部撤销信息。
    fn load_change(&self, id: &str) -> Result<ChangeRecord, CommandError> {
        let log = envelope::load_json(&self.record_path("changes", id)?, &CORRUPT)?
            .ok_or_else(|| CommandError::new("AGENT_CHANGE_MISSING", "改动记录不存在"))?;
        self.reconcile(log)
    }

    /// 获取差异时同时核对未完成日志，永远展示真实文件状态。
    pub(crate) fn get_change(&self, id: &str) -> Result<AgentChange, CommandError> {
        Ok(self.load_change(id)?.change)
    }

    /// 普通文档和新建文档沿用原有的关联卡片保护。
    pub(crate) fn undo(&self, id: &str, has_cards: bool) -> Result<AgentChange, CommandError> {
        self.undo_inner(id, has_cards, None)
    }

    /// 结构化更新需在同一把路径锁下恢复卡片状态和正文。
    pub(crate) fn undo_with_cards(
        &self,
        id: &str,
        cards: &CardStore,
    ) -> Result<AgentChange, CommandError> {
        self.undo_inner(id, true, Some(cards))
    }

    /// 撤销仅恢复没有后续编辑的文件，新建笔记以回收副本保留。
    fn undo_inner(
        &self,
        id: &str,
        has_cards: bool,
        cards: Option<&CardStore>,
    ) -> Result<AgentChange, CommandError> {
        let mut log = self.load_change(id)?;
        let change = &log.change;
        if change.state == "undone" {
            return Ok(log.change);
        }
        // 撤销同样是笔记写入：与 apply_change 共用同一把按路径锁。
        let key = crate::vaultfs::sanitize_agent_document(&change.path)?;
        let lock = super::path_locks::lock(&key)?;
        let _guard = super::path_locks::enter(&lock);
        let target = self.vault.agent_document_path(&key)?;
        let current = std::fs::read_to_string(&target)?;
        if change.state != "applied"
            || hash(&current) != change.after_hash
            || (change.before.is_none() && has_cards)
        {
            return Err(CommandError::new(
                "AGENT_UNDO_CONFLICT",
                "笔记已有后续编辑或关联卡片，无法直接撤销；可查看原始内容",
            ));
        }
        log.change.state = "undoing".into();
        let record = self.record_path("changes", id)?;
        envelope::save_json(&record, &log)?;
        if let Some(before) = &log.change.before {
            let restore = || envelope::write_atomic(&target, before.as_bytes());
            if let Some(cards) = cards.filter(|_| !log.statuses.is_empty()) {
                page_status::restore(&self.vault, cards, &key, &log.statuses, restore)?;
            } else {
                restore()?;
            }
        } else {
            // 回收副本保留原扩展名：单词组撤销后仍能按 .qword 还原。
            let extension = crate::vaultfs::documents::DocumentKind::of_path(&key)
                .map(|kind| kind.extension())
                .unwrap_or(".md");
            let recycle = self
                .vault
                .safe_path(&format!(".quailcard/agent/.recycle/{id}{extension}"))?;
            if let Some(parent) = recycle.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(target, recycle)?;
        }
        log.change.state = "undone".into();
        envelope::save_json(&record, &log)?;
        Ok(log.change)
    }
}
