//! 学习事实与偏好、会话分开存储。隐藏目录避免卡片加载器误认 JSON。
use super::{
    changes::hash, envelope, now_timestamp, AgentFiles, AgentSession, CommandError, CorruptPolicy,
    Value, CORRUPT,
};
use crate::vaultfs::sanitize_agent_document;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

#[cfg(test)]
#[path = "agent_progress_activity_tests.rs"]
mod activity_tests;
#[path = "agent_progress_capture.rs"]
mod capture;
#[path = "agent_progress_query.rs"]
mod query;
#[path = "agent_progress_reviews.rs"]
mod reviews;
#[cfg(test)]
#[path = "agent_progress_tests.rs"]
mod tests;

const STORE: &str = ".quailcard/agent/.learning/records.json";
const CACHE: &str = ".quailcard/agent/.learning/recent.json";
static WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Results {
    total: usize,
    remembered: usize,
    hard: usize,
    forgot: usize,
    remaining: usize,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct LearningRecord {
    id: String,
    kind: String,
    session_id: String,
    source_message_ids: Vec<String>,
    subject: String,
    topic: String,
    status: String,
    covered: Vec<String>,
    difficulties: Vec<String>,
    corrections: Vec<String>,
    evidence: Vec<String>,
    next_steps: Vec<String>,
    related_notes: Vec<String>,
    generated_note: Option<String>,
    created_at: i64,
    updated_at: i64,
    review_results: Option<Results>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LearningState {
    enabled: bool,
    track_words: bool,
    records: Vec<LearningRecord>,
    recent_topics: Vec<LearningRecord>,
    summary: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LearningWord {
    word: String,
    source_path: Option<String>,
    group_path: Option<String>,
    session_id: Option<String>,
    message_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Ledger {
    format_version: u64,
    enabled: bool,
    track_words: bool,
    records: BTreeMap<String, LearningRecord>,
    deleted: BTreeSet<String>,
    edited: BTreeSet<String>,
    notes: BTreeMap<String, String>,
    snapshots: BTreeMap<String, reviews::Snapshot>,
    review_corrections: BTreeMap<String, Vec<String>>,
    scope_boundaries: BTreeMap<String, String>,
    /// 只留轮次与各知识点的指纹。删除后可拦截同一来源改名重放，无须留下被删除的内容。
    observations_by_turn: BTreeMap<String, BTreeSet<String>>,
    paused_at: Option<i64>,
    paused: Vec<(i64, i64)>,
}
impl Default for Ledger {
    /// 首次启用时可直接接续已有正式复习。
    fn default() -> Self {
        Self {
            format_version: 1,
            enabled: true,
            track_words: true,
            records: BTreeMap::new(),
            deleted: BTreeSet::new(),
            edited: BTreeSet::new(),
            notes: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            review_corrections: BTreeMap::new(),
            scope_boundaries: BTreeMap::new(),
            observations_by_turn: BTreeMap::new(),
            paused_at: None,
            paused: Vec::new(),
        }
    }
}

/// 对原始日志和可再生缓存的操作串行化，多个 AgentFiles 不会互相覆盖。
fn lock() -> Result<std::sync::MutexGuard<'static, ()>, CommandError> {
    WRITE
        .lock()
        .map_err(|_| CommandError::new("INTERNAL_ERROR", "学习记录暂时不可用"))
}

/// 对导入的字符串和模型字段施加相同限制。
fn valid(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains('\0')
}

impl LearningRecord {
    /// 只校验允许用户和模型编辑的知识字段。
    fn validate(&self) -> Result<(), CommandError> {
        if !valid(&self.subject, 80)
            || !valid(&self.topic, 200)
            || [
                &self.covered,
                &self.difficulties,
                &self.corrections,
                &self.evidence,
                &self.next_steps,
            ]
            .iter()
            .any(|list| list.len() > 16 || list.iter().any(|v| !valid(v, 300)))
        {
            return Err(CommandError::validation("学习主题或观察内容无效或过长"));
        }
        Ok(())
    }
    /// 讲解、用户自述和一次答题均不能推出稳定掌握。
    fn observed_status(&self) -> String {
        if !self.difficulties.is_empty() {
            "needsPractice"
        } else if !self.evidence.is_empty() || !self.corrections.is_empty() {
            "unverified"
        } else if !self.next_steps.is_empty() {
            "learning"
        } else {
            "exposed"
        }
        .into()
    }
}

impl AgentFiles {
    /// 仅缺失时初始化；损坏与未来版本保留原件。
    fn ledger(&self) -> Result<Ledger, CommandError> {
        let path = self.vault.safe_path(STORE)?;
        let stored = envelope::load_json(&path, &CORRUPT)?;
        if stored.is_none() && path.try_exists()? {
            return Err(CommandError::validation("学习记录无法读取"));
        }
        Ok(stored.unwrap_or_default())
    }
    /// 先成功提交原始记录，缓存失效失败时仍可通过内容摘要校验。
    fn modify(
        &self,
        action: impl FnOnce(&mut Ledger) -> Result<bool, CommandError>,
    ) -> Result<(), CommandError> {
        let _guard = lock()?;
        let mut ledger = self.ledger()?;
        if action(&mut ledger)? {
            ledger.format_version = 1;
            envelope::save_json(&self.vault.safe_path(STORE)?, &ledger)?;
            let _ = self.drop_recent();
        }
        Ok(())
    }
    /// 仅删除可再生的摘要，不碰原始事实和笔记。
    fn drop_recent(&self) -> Result<(), CommandError> {
        let path = self.vault.safe_path(CACHE)?;
        if path.try_exists()? {
            let _: Option<Value> = envelope::load_json(&path, &CorruptPolicy::BackupAndRegenerate)?;
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }
    /// 与重新生成缓存的读操作互斥。
    pub(crate) fn clear_learning_cache(&self) -> Result<(), CommandError> {
        let _guard = lock()?;
        self.drop_recent()
    }
    /// 记录关闭区间，重新开启时不补采这段时间的评分。
    pub(crate) fn save_learning_settings(
        &self,
        enabled: bool,
        track_words: bool,
    ) -> Result<(), CommandError> {
        self.modify(|data| {
            if data.enabled != enabled {
                if enabled {
                    if let Some(start) = data.paused_at.take() {
                        data.paused.push((start, now_timestamp()));
                    }
                } else {
                    data.paused_at = Some(now_timestamp());
                }
            }
            data.enabled = enabled;
            data.track_words = track_words;
            Ok(true)
        })
    }
    /// 正式成绩只接受旁注；用户修订优先于后续的自动重放。
    pub(crate) fn update_learning_record(&self, edit: LearningRecord) -> Result<(), CommandError> {
        self.modify(|data| {
            if let Some(row) = data.records.get_mut(&edit.id) {
                edit.validate()?;
                row.subject = edit.subject;
                row.topic = edit.topic;
                row.covered = edit.covered;
                row.difficulties = edit.difficulties;
                row.corrections = edit.corrections;
                row.evidence = edit.evidence;
                row.next_steps = edit.next_steps;
                if !matches!(
                    edit.status.as_str(),
                    "exposed"
                        | "learning"
                        | "needsPractice"
                        | "proficient"
                        | "consolidated"
                        | "unverified"
                ) {
                    return Err(CommandError::validation("学习状态无效"));
                }
                row.status = edit.status;
                row.updated_at = now_timestamp();
                data.edited.insert(edit.id);
            } else {
                if edit.corrections.len() > 16
                    || edit.corrections.iter().any(|v| !valid(v, 300))
                    || !self.review_rows(data, &[])?.iter().any(|r| r.id == edit.id)
                {
                    return Err(CommandError::validation("复习记录或纠正内容无效"));
                }
                data.review_corrections.insert(edit.id, edit.corrections);
            }
            Ok(true)
        })
    }
    /// 保留来源指纹防止重放复活，复习投影删除不会调用评分接口。
    pub(crate) fn delete_learning_record(&self, id: &str) -> Result<(), CommandError> {
        self.modify(|data| {
            if data.deleted.contains(id) {
                return Ok(false);
            }
            if data.records.remove(id).is_none()
                && !self.review_rows(data, &[])?.iter().any(|r| r.id == id)
            {
                return Err(CommandError::validation("学习记录不存在"));
            }
            data.edited.remove(id);
            data.review_corrections.remove(id);
            data.deleted.insert(id.into());
            Ok(true)
        })
    }
    /// 只关联实际落盘的 Markdown 文档，独立笔记生命周期不受学习记录影响。
    pub(crate) fn link_learning_note(
        &self,
        session_id: &str,
        path: &str,
    ) -> Result<(), CommandError> {
        let path = self.exists(path)?;
        if !path.to_ascii_lowercase().ends_with(".md")
            || self.session(session_id)?.parent_session_id.is_some()
        {
            return Err(CommandError::validation("学习笔记来源无效"));
        }
        self.modify(|data| {
            if !data.enabled {
                return Ok(false);
            }
            data.notes.insert(session_id.into(), path);
            Ok(true)
        })
    }
}
