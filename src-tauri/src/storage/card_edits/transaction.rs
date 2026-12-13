//! 写入前核对磁盘快照。替换失败时逐个逆序恢复已发布文件，最后才允许调用者更新缓存。
use super::{conflict, Collection};
use crate::{
    error::CommandError,
    storage::{
        card_files::card_relative_path,
        card_records::NoteCardsFile,
        envelope::{self, CorruptPolicy},
    },
    vaultfs::{documents::DocumentKind, VaultState},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};
use uuid::Uuid;

type Documents = BTreeMap<String, String>;
const INVALID: CorruptPolicy = CorruptPolicy::Reject {
    code: "CARD_EDIT_CORRUPT",
    message: "卡片或撤销记录异常，请检查备份后重试",
};

/// 持久撤销只保存原题内容和被改写的结构化文档。不复制用户的回答与复习记录。
#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Undo {
    format_version: u64,
    id: String,
    primary: String,
    pub(super) before: Collection,
    documents: Documents,
    after_hash: String,
}

/// 摘要包括调度、作答和所有涉及的正文，后续复习或外部修改后不能强制撤销。
fn fingerprint(data: &Collection, docs: &Documents) -> Result<String, CommandError> {
    let bytes = serde_json::to_vec(&(data, docs))
        .map_err(|_| CommandError::validation("无法核对卡片快照"))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// 撤销身份限定为本地生成的 UUID，不接受模型提交任意文件路径。
fn record_path(vault: &VaultState, id: &str) -> Result<PathBuf, CommandError> {
    let id = Uuid::parse_str(id).map_err(|_| CommandError::validation("无效的撤销编号"))?;
    vault.safe_path(&format!(".quailcard/agent/.card-edits/{id}.json"))
}

/// 只接受当前主文档签发的记录，再由调用者检查其中的每一条路径。
pub(super) fn load_undo(
    vault: &VaultState,
    args: &Value,
    primary: &str,
) -> Result<Undo, CommandError> {
    let id = args["undoId"].as_str().unwrap_or_default();
    envelope::load_json::<Undo>(&record_path(vault, id)?, &INVALID)?
        .filter(|u| u.primary == primary && u.id == id && u.before.contains_key(primary))
        .ok_or_else(|| {
            CommandError::new(
                "CARD_UNDO_UNAVAILABLE",
                "撤销记录不存在、已使用或不属于该文档",
            )
        })
}

impl Undo {
    /// 保留相同 ID 的现有调度与历史。新建且未复习的卡片在撤销时移除。
    pub(super) fn restore(
        &self,
        current: &Collection,
        originals: &Documents,
        after: &mut Collection,
        updated: &mut Documents,
    ) -> Result<(), CommandError> {
        if fingerprint(current, originals)? != self.after_hash {
            return Err(conflict());
        }
        after.clone_from(&self.before);
        let existing: BTreeMap<_, _> = current.values().flatten().map(|c| (&c.id, c)).collect();
        for card in after.values_mut().flatten() {
            let now = existing.get(&card.id).ok_or_else(conflict)?;
            card.review.clone_from(&now.review);
            card.history.clone_from(&now.history);
        }
        for (path, original) in &self.documents {
            if !after.contains_key(path) {
                return Err(conflict());
            }
            match DocumentKind::of_path(path) {
                Some(DocumentKind::CardDeck) => {
                    crate::card_deck::parse(original)?;
                }
                Some(DocumentKind::WordGroup) => {
                    crate::word_group::parse(original)?;
                }
                _ => return Err(conflict()),
            }
            updated.insert(path.clone(), original.clone());
        }
        Ok(())
    }
}

pub(super) struct Plan<'a> {
    pub(super) vault: &'a VaultState,
    pub(super) primary: &'a str,
    pub(super) before: &'a Collection,
    pub(super) after: &'a Collection,
    pub(super) originals: &'a Documents,
    pub(super) updated: &'a Documents,
}

impl Plan<'_> {
    /// 写前构造所有变更并校验旧镜像，包含未重扫的外部修改和损坏文件。
    fn files(&self) -> Result<Vec<Replacement>, CommandError> {
        let mut files = Vec::new();
        for (path, cards) in self.after {
            let target = self.vault.agent_document_path(path)?;
            let original = &self.originals[path];
            if std::fs::read_to_string(&target)? != *original {
                return Err(conflict());
            }
            if original != &self.updated[path] {
                files.push(Replacement {
                    path: target,
                    before: Some(original.as_bytes().to_vec()),
                    after: Some(self.updated[path].as_bytes().to_vec()),
                });
            }
            let relative = card_relative_path(path)?
                .to_string_lossy()
                .replace('\\', "/");
            let mirror = self.vault.safe_path(&relative)?;
            let old = if mirror.try_exists()? {
                Some(std::fs::read(&mirror)?)
            } else {
                None
            };
            let mut disk =
                envelope::load_json::<NoteCardsFile>(&mirror, &INVALID)?.unwrap_or_default();
            disk.cards.sort_by_key(|card| card.position);
            if (!disk.note_path.is_empty() && disk.note_path != *path)
                || disk.cards != self.before[path]
            {
                return Err(conflict());
            }
            if cards == &self.before[path] {
                continue;
            }
            let after = if cards.is_empty() {
                None
            } else {
                let file = NoteCardsFile {
                    note_path: path.clone(),
                    cards: cards.clone(),
                    ..Default::default()
                };
                Some(
                    serde_json::to_vec_pretty(&file)
                        .map_err(|_| CommandError::validation("卡片序列化失败"))?,
                )
            };
            files.push(Replacement {
                path: mirror,
                before: old,
                after,
            });
        }
        Ok(files)
    }

    /// 预览也需能发现外部改写和损坏的磁盘镜像，但绝不创建日志或临时文件。
    pub(super) fn validate(&self) -> Result<(), CommandError> {
        self.files().map(|_| ())
    }

    /// 保存撤销记录时清除每张卡的评分数据。原文只存实际改写过的结构化文件。
    fn undo(&self) -> Result<Undo, CommandError> {
        let mut before = self.before.clone();
        for card in before.values_mut().flatten() {
            card.history.clear();
            card.review = Default::default();
        }
        let documents = self
            .originals
            .iter()
            .filter(|(path, text)| self.updated.get(*path) != Some(*text))
            .map(|(path, text)| (path.clone(), text.clone()))
            .collect();
        Ok(Undo {
            format_version: envelope::CURRENT_FORMAT_VERSION,
            id: Uuid::now_v7().to_string(),
            primary: self.primary.to_owned(),
            before,
            documents,
            after_hash: fingerprint(self.after, self.updated)?,
        })
    }

    /// 撤销记录与正文同批落盘。永久清除不产生可还原的快照。
    pub(super) fn commit(
        &self,
        undo: Option<&Undo>,
        permanent: bool,
    ) -> Result<Option<String>, CommandError> {
        let mut files = self.files()?;
        let mut id = None;
        if let Some(previous) = undo {
            let path = record_path(self.vault, &previous.id)?;
            files.push(Replacement {
                before: Some(std::fs::read(&path)?),
                path,
                after: None,
            });
        } else if !permanent {
            let log = self.undo()?;
            files.insert(
                0,
                Replacement {
                    path: record_path(self.vault, &log.id)?,
                    before: None,
                    after: Some(
                        serde_json::to_vec(&log)
                            .map_err(|_| CommandError::validation("撤销记录序列化失败"))?,
                    ),
                },
            );
            id = Some(log.id);
        }
        replace_all(&files)?;
        Ok(id)
    }
}

/// 每个路径仅允许出现一次。回滚使用原始字节，格式和未知字段也原样还原。
struct Replacement {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

impl Replacement {
    /// 替换前再次核对磁盘，发生外部写入时也不能在回滚中踩掉它。
    fn apply(&self, reverse: bool) -> Result<(), CommandError> {
        let (expected, target) = if reverse {
            (&self.after, &self.before)
        } else {
            (&self.before, &self.after)
        };
        let current = if self.path.try_exists()? {
            Some(std::fs::read(&self.path)?)
        } else {
            None
        };
        if current != *expected {
            return Err(conflict());
        }
        if let Some(bytes) = target {
            envelope::write_atomic(&self.path, bytes)
        } else {
            std::fs::remove_file(&self.path).map_err(Into::into)
        }
    }
}

/// 失败时继续恢复其余文件。若介质本身故障无法恢复，明确报告，不能假称回滚成功。
fn replace_all(files: &[Replacement]) -> Result<(), CommandError> {
    for (i, file) in files.iter().enumerate() {
        if let Err(error) = file.apply(false) {
            let mut failed = false;
            for previous in files[..i].iter().rev() {
                failed |= previous.apply(true).is_err();
            }
            if failed {
                return Err(CommandError::new(
                    "CARD_ROLLBACK_FAILED",
                    "部分文件无法恢复，请检查磁盘与备份并重扫知识库",
                ));
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 第二个文件在提交前被占用，先前替换的原始字节必须完好无损。
    fn late_failure_reverts_written_files() {
        let dir = crate::storage::testutil::TempDir::new();
        let path = dir.path().join("first");
        std::fs::write(&path, b"original\r\n").unwrap();
        let files = [
            Replacement {
                path: path.clone(),
                before: Some(b"original\r\n".to_vec()),
                after: Some(vec![1]),
            },
            Replacement {
                path: dir.path().join("missing"),
                before: Some(vec![2]),
                after: None,
            },
        ];
        assert!(replace_all(&files).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"original\r\n");
    }
}
