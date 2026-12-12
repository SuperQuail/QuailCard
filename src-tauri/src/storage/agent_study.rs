//! 学习笔记的进度指针与原有可撤销 change 日志配对，正文始终以 Vault 文件为准。
use super::{changes, envelope, AgentFiles, CORRUPT};
use crate::{
    agent_models::{AgentChange, AgentSession},
    error::CommandError,
    services::agent_ports::AgentRepository,
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Mutex,
};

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
}

#[derive(Default)]
pub(crate) struct Base {
    pub path: String,
    pub hash: Option<String>,
    pub seen: BTreeSet<String>,
    pub revision: String,
}

/// 提交数据由后端生成，前端只知道一次性身份。
pub(crate) struct Update {
    pub session: String,
    pub scope: Vec<String>,
    pub base: Base,
    pub review_keys: Vec<String>,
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
                            question: card.front.chars().take(1200).collect(),
                            answer: card.back.chars().take(1200).collect(),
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
                || !change.path.starts_with("学习笔记/")
                || !change.path.ends_with(".md")
            {
                return Err(conflict());
            }
            base.path = change.path;
            base.revision = change.id;
            base.hash = Some(change.after_hash);
            base.seen.extend(
                ledger
                    .revisions
                    .iter()
                    .flat_map(|v| v.added.iter().cloned()),
            );
            break;
        }
        Ok((ledger, base))
    }

    /// 预览只读取关联与文件存在性，不生成文件夹、占位文件或操作记录。
    pub(crate) fn study_base(&self, session: &str) -> Result<Base, CommandError> {
        let (_, base) = self.study_history(session)?;
        if base.hash.is_some() {
            self.exists(&base.path).map_err(|_| conflict())?;
        }
        Ok(base)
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
            if !self.vault.agent_document_path(&path)?.try_exists()? {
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
        let note = self.read(&base.path)?;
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
        let path = &update.base.path;
        let change = self.change(id, path, &update.body, update.base.hash.as_deref())?;
        ledger.format_version = envelope::CURRENT_FORMAT_VERSION;
        ledger.revisions.push(Revision {
            change_id: id.into(),
            added: update.added,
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
