//! 学习笔记的进度指针与原有可撤销 change 日志配对，正文始终以 Vault 文件为准。
use super::{changes, envelope, AgentFiles, CORRUPT};
use crate::{
    agent_models::{AgentChange, AgentSession},
    error::CommandError,
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Mutex,
};

#[cfg(test)]
#[path = "agent_study_tests.rs"]
mod tests;

static COMMIT: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Ledger {
    format_version: u64,
    revisions: Vec<Revision>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Revision {
    change_id: String,
    added: Vec<String>,
    // 重建保留旧链供撤销回退，但不继承旧正文的去重集合。
    recreated: bool,
    edited: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Base {
    pub path: String,
    pub hash: Option<String>,
    pub seen: BTreeSet<String>,
    pub revision: String,
    pub recreate: bool,
    pub edited: bool,
}

/// 提交数据由后端生成，前端只知道一次性身份。
#[derive(Clone)]
pub(crate) struct Update {
    pub session: String,
    pub scope: Vec<String>,
    pub base: Base,
    pub added: Vec<String>,
    pub body: String,
}

/// 保持与 reviewSession.operation 的消息、轮次、卡片和版本四段身份一致。
fn review_message<'a>(key: &'a str, card: &str) -> Option<&'a str> {
    let mut parts = key.split(':');
    let message = parts.next()?;
    parts.next()?.parse::<u64>().ok()?;
    if parts.next()? != card {
        return None;
    }
    parts.next()?.parse::<u64>().ok()?;
    (parts.next().is_none() && !message.is_empty()).then_some(message)
}

pub(crate) struct Review {
    pub key: String,
    pub path: String,
    pub question: String,
    pub answer: String,
    pub rating: String,
}

/// 去重仍用历史键；提交复验另含完整题面和评分，避免新复习改变既有快照。
pub(crate) fn review_fingerprint(review: &Review) -> String {
    changes::hash(
        &serde_json::json!([
            review.key,
            review.path,
            review.question,
            review.answer,
            review.rating
        ])
        .to_string(),
    )
}

impl Storage {
    /// 只认真实评分历史。改档、撤回及再次复习均由卡片历史决定，忽略 UI 的 stats 和答案草稿。
    pub(crate) fn study_reviews(
        &self,
        root: &Path,
        session: &AgentSession,
        scope: &[String],
    ) -> Result<Vec<Review>, CommandError> {
        let messages: BTreeMap<_, _> = session
            .messages
            .iter()
            .filter(|m| m.kind == "review")
            .map(|m| (m.id.as_str(), &m.data["paths"]))
            .collect();
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "复习历史暂时不可用"))?;
        if state.root.as_deref() != Some(root) {
            return Err(conflict());
        }
        let mut reviews = BTreeMap::new();
        for (path, cards) in &state.notes {
            if !scope.is_empty() && scope.binary_search(path).is_err() {
                continue;
            }
            for card in cards {
                for record in &card.history {
                    let Some(id) = review_message(&record.idempotency_key, &card.id) else {
                        continue;
                    };
                    let Some(paths) = messages.get(id).and_then(|p| p.as_array()) else {
                        continue;
                    };
                    if !paths.is_empty() && !paths.iter().any(|p| p == path.as_str()) {
                        continue;
                    }
                    if !matches!(record.result.as_str(), "again" | "hard" | "good") {
                        continue;
                    }
                    let key = changes::hash(&format!(
                        "{}:{}:{}",
                        record.idempotency_key, record.id, record.result
                    ));
                    reviews.insert(
                        key.clone(),
                        Review {
                            key,
                            path: path.clone(),
                            question: card.front.clone(),
                            answer: card.back.clone(),
                            rating: record.result.clone(),
                        },
                    );
                }
            }
        }
        Ok(reviews.into_values().collect())
    }
}

/// 手动修改、切换知识库、并发生成都要求重新确认来源和目标。
pub(crate) fn conflict() -> CommandError {
    CommandError::new(
        "AGENT_NOTE_CONFLICT",
        "知识库、学习内容或笔记已变化，已停止写入以保护现有内容",
    )
}

impl AgentFiles {
    /// 前端已展开目录，仍须逐项检查真实存在，失效时禁止降级为全库。
    pub(crate) fn study_scope(&self, paths: &[String]) -> Result<Vec<String>, CommandError> {
        let mut files = self.validate_selection(paths)?;
        files.sort();
        Ok(files)
    }

    /// 多张卡可以来自同一篇笔记，提交时每个来源只需复验一次。
    pub(crate) fn validate_review_sources(&self, reviews: &[Review]) -> Result<(), CommandError> {
        for path in reviews.iter().map(|r| &r.path).collect::<BTreeSet<_>>() {
            self.exists(path)?;
        }
        Ok(())
    }

    /// 只允许独立根会话主动保存，子任务不能借此扩大写入权限。
    pub(crate) fn study_session(&self, id: &str) -> Result<AgentSession, CommandError> {
        let session = self.session(id)?;
        if session.parent_session_id.is_some() {
            return Err(CommandError::validation("请在主会话生成学习笔记"));
        }
        Ok(session)
    }

    /// 查找最后一个仍生效的版本；撤销后按历史回退去重边界，首次创建被撤销则允许重建。
    fn study_history(&self, session: &str) -> Result<(Ledger, Base), CommandError> {
        let mut ledger: Ledger =
            envelope::load_json(&self.record_path("study", session)?, &CORRUPT)?
                .unwrap_or_default();
        let mut base = Base::default();
        while let Some(last) = ledger.revisions.last() {
            // 准备阶段保持只读，不能触发 get_change 对中断日志的落盘修复。
            let change: AgentChange =
                envelope::load_json(&self.record_path("changes", &last.change_id)?, &CORRUPT)?
                    .ok_or_else(conflict)?;
            if change.id != last.change_id {
                return Err(conflict());
            }
            if matches!(change.state.as_str(), "undone" | "notApplied") {
                ledger.revisions.pop();
                continue;
            }
            if change.state != "applied"
                || changes::hash(&change.after) != change.after_hash
                || !change.path.starts_with("学习笔记/")
                || !change.path.ends_with(".md")
            {
                return Err(conflict());
            }
            base.path = change.path;
            base.revision = change.id;
            base.hash = Some(change.after_hash);
            base.edited = last.edited;
            for revision in ledger.revisions.iter().rev() {
                base.seen.extend(revision.added.iter().cloned());
                if revision.recreated {
                    break;
                }
            }
            break;
        }
        Ok((ledger, base))
    }

    /// 只接受后端生成的单层路径；权限错误、链接、同名目录和库根失效均不能授权重建。
    fn study_exists(&self, path: &str) -> Result<bool, CommandError> {
        let name = path.strip_prefix("学习笔记/").ok_or_else(conflict)?;
        if name.contains(['/', '\\']) || !name.ends_with(".md") {
            return Err(conflict());
        }
        let target = self
            .vault
            .agent_document_path(path)
            .map_err(|_| conflict())?;
        let parent = target.parent().ok_or_else(conflict)?;
        let root = parent.parent().ok_or_else(conflict)?;
        if !root.is_dir() || root.canonicalize().map_err(|_| conflict())? != root {
            return Err(conflict());
        }
        match parent.canonicalize() {
            Ok(dir) if dir == parent && parent.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            _ => return Err(conflict()),
        }
        match target.symlink_metadata() {
            Ok(meta) if meta.is_file() => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            _ => Err(conflict()),
        }
    }

    /// 预览只读取关联与文件存在性，不生成文件夹、占位文件或操作记录。
    pub(crate) fn study_base(&self, session: &str) -> Result<Base, CommandError> {
        self.study_target(session, false)
    }

    /// 只从可验证的历史版本发出重建许可，保留原修订供提交复验。
    fn study_target(&self, session: &str, recreate: bool) -> Result<Base, CommandError> {
        let (_, base) = self.study_history(session)?;
        if base.hash.is_none() || self.study_exists(&base.path)? {
            return Ok(base);
        }
        if !recreate {
            return Err(CommandError::new(
                "AGENT_STUDY_MISSING",
                "原学习笔记已丢失，请确认是否重建",
            ));
        }
        Ok(Base {
            revision: base.revision,
            recreate: true,
            ..Default::default()
        })
    }

    /// 快照记录本次读到的字节版本；手改保护随修订传递，只有确认缺失才开启新的去重区间。
    pub(crate) fn study_snapshot(
        &self,
        session: &str,
        recreate: bool,
    ) -> Result<(Base, String, bool), CommandError> {
        let mut base = if recreate {
            self.study_target(session, true)?
        } else {
            self.study_base(session)?
        };
        if base.hash.is_none() {
            return Ok((base, String::new(), false));
        }
        let note = self.read_large(&base.path).map_err(|_| conflict())?;
        let body = note["content"].as_str().ok_or_else(conflict)?.to_owned();
        let hash = changes::hash(&body);
        base.edited |= base.hash.as_ref() != Some(&hash);
        base.hash = Some(hash);
        let edited = base.edited;
        Ok((base, body, edited))
    }

    /// 日期与净化标题均来自后端；碰撞时只尝试新路径，真实写入继续要求目标不存在。
    pub(crate) fn study_path(&self, name: &str) -> Result<String, CommandError> {
        for index in 1..=1000 {
            let suffix = if index == 1 {
                String::new()
            } else {
                format!(" ({index})")
            };
            let path = format!("学习笔记/{name}{suffix}.md");
            if !self.study_exists(&path)? {
                return Ok(path);
            }
        }
        Err(CommandError::validation("同名学习笔记过多，请整理后重试"))
    }

    /// 追加时核对上次真实写入版本，拒绝将用户的手改正文交给模型重写。
    pub(crate) fn study_original(&self, base: &Base) -> Result<String, CommandError> {
        let Some(hash) = &base.hash else {
            return Ok(String::new());
        };
        let note = self.read_large(&base.path)?;
        if note["hash"].as_str() != Some(hash.as_str()) {
            return Err(conflict());
        }
        Ok(note["content"].as_str().ok_or_else(conflict)?.to_owned())
    }

    /// 串行化同会话不同标题的首次提交。写日志与正文走原 change，后续关联失败时按哈希安全撤销。
    pub(crate) fn commit_study(
        &self,
        id: &str,
        update: Update,
    ) -> Result<AgentChange, CommandError> {
        let _guard = COMMIT.lock().map_err(|_| conflict())?;
        self.study_session(&update.session)?;
        self.study_scope(&update.scope)?;
        let (mut ledger, current) = self.study_history(&update.session)?;
        if current.revision != update.base.revision {
            return Err(conflict());
        }
        let record = self.record_path("study", &update.session)?;
        let base = &update.base;
        let path = &base.path;
        // change 会幂等返回旧日志，不能让复用的身份再次推进去重边界。
        if self.record_path("changes", id)?.try_exists()?
            || self.study_exists(path)? != base.hash.is_some()
        {
            return Err(conflict());
        }
        let edited = if base.recreate {
            if current.hash.is_none()
                || base.hash.is_some()
                || !base.seen.is_empty()
                || self.study_exists(&current.path)?
            {
                return Err(conflict());
            }
            false
        } else {
            if current.hash.is_some() != base.hash.is_some()
                || (current.hash.is_some() && current.path != *path)
            {
                return Err(conflict());
            }
            current.edited || current.hash != base.hash
        };
        if edited {
            let original = self.study_original(base)?;
            if !update.body.starts_with(&original) {
                return Err(conflict());
            }
        }
        let change =
            self.apply_study_change(id, path, &update.body, update.base.hash.as_deref())?;
        ledger.format_version = envelope::CURRENT_FORMAT_VERSION;
        ledger.revisions.push(Revision {
            change_id: id.into(),
            added: update.added,
            recreated: base.recreate,
            edited,
        });
        if let Err(error) = envelope::save_json(&record, &ledger)
            .and_then(|_| self.link_learning_note(&update.session, path))
        {
            self.undo(id, false)?;
            return Err(error);
        }
        Ok(change)
    }
}
