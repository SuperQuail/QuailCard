//! 冻结本次使用的材料和版本。允许快照之后追加新学习活动，撤回、越权和改写则停止。
use super::{conflict, generate, service, AgentFiles, CommandError, Storage, Update};
use crate::{
    agent_models::AgentSession,
    storage::agent::study::{review_fingerprint, Base},
};
use std::{collections::BTreeSet, path::Path};

pub(super) struct Snapshot {
    pub session: String,
    pub scope: Vec<String>,
    pub material: service::Material,
    pub base: Base,
    pub original: String,
    pub edited: bool,
    pub date: String,
    pub check: Check,
    pub cache: generate::Cache,
    pub model: Option<String>,
}

/// 仅保留校验所需的身份，交付草稿后不再持有原始对话或模型缓存。
#[derive(Default)]
pub(super) struct Check {
    selection: Vec<String>,
    boundary: Option<String>,
    dialogue_keys: BTreeSet<String>,
    observations: BTreeSet<String>,
    reviews: BTreeSet<String>,
}

impl Check {
    /// 对话允许增长；压缩游标与资料授权边界必须分别比较。
    fn scope_valid(&self, current: &AgentSession, scope: &[String]) -> bool {
        let mut selection = current.selected_paths.clone();
        selection.sort();
        let marker = current.scope_through.as_deref().or_else(|| {
            (current.summary == AgentSession::SCOPE_NOTICE)
                .then_some(current.summary_through.as_deref())
                .flatten()
        });
        (selection == self.selection || selection == scope) && self.boundary.as_deref() == marker
    }

    /// 校验既有项仍在授权内。新复习、新对话和新查词不会让正在整理的快照失效。
    pub fn verify(
        &self,
        storage: &Storage,
        vault: &Path,
        session: &str,
        scope: &[String],
        base: &Base,
    ) -> Result<(), CommandError> {
        let files = AgentFiles::new(vault)?;
        if files.study_scope(scope)? != scope {
            return Err(conflict());
        }
        let current = files.study_session(session)?;
        if !self.scope_valid(&current, scope) {
            return Err(conflict());
        }
        if !self.dialogue_keys.is_empty() {
            let available = service::Material::collect(&current, &base.seen, scope)
                .added
                .into_iter()
                .collect::<BTreeSet<_>>();
            if !self.dialogue_keys.is_subset(&available) {
                return Err(conflict());
            }
        }
        if !self.observations.is_empty() {
            let keys = files
                .study_observations(session, scope)?
                .into_iter()
                .map(|(key, _, _)| key)
                .collect::<BTreeSet<_>>();
            if !self.observations.is_subset(&keys) {
                return Err(conflict());
            }
        }
        if !self.reviews.is_empty() {
            let current_reviews = storage.study_reviews(vault, &current, scope)?;
            let wanted = &self.reviews;
            let retained = current_reviews
                .into_iter()
                .filter(|r| wanted.contains(&review_fingerprint(r)))
                .collect::<Vec<_>>();
            if wanted.len() != retained.len() {
                return Err(conflict());
            }
            files.validate_review_sources(&retained)?;
        }
        Ok(())
    }
}

impl Snapshot {
    /// 在第一个模型请求之前收集一次。既有正文留在本地，不进入分批与模型详情。
    pub fn collect(
        storage: &Storage,
        vault: &Path,
        session_id: &str,
        paths: &[String],
        date: String,
        recreate: bool,
    ) -> Result<Self, CommandError> {
        let files = AgentFiles::new(vault)?;
        let session = files.study_session(session_id)?;
        let scope = files.study_scope(paths)?;
        let (base, original, edited) = files.study_snapshot(session_id, recreate)?;
        let mut material = service::Material::collect(&session, &base.seen, &scope);
        let dialogue_keys = material.added.iter().cloned().collect();
        let mut reviews = storage.study_reviews(vault, &session, &scope)?;
        reviews.retain(|r| !base.seen.contains(&r.key));
        files.validate_review_sources(&reviews)?;
        let review_keys = reviews.iter().map(review_fingerprint).collect();
        for review in reviews {
            material.review(
                review.key,
                review.path,
                review.question,
                review.answer,
                review.rating,
            );
        }
        material.observe(&base.seen, files.study_observations(session_id, &scope)?);
        material.sources.retain(|p| files.exists(p).is_ok());
        let mut selection = session.selected_paths;
        selection.sort();
        let boundary = session.scope_through.or_else(|| {
            (session.summary == AgentSession::SCOPE_NOTICE)
                .then_some(session.summary_through)
                .flatten()
        });
        let check = Check {
            selection,
            boundary,
            dialogue_keys,
            observations: material.observations.clone(),
            reviews: review_keys,
        };
        Ok(Self {
            session: session_id.into(),
            scope,
            material,
            base,
            original,
            edited,
            date,
            check,
            cache: generate::Cache::default(),
            model: None,
        })
    }

    /// 输出仅含本次成功处理的身份；由存储层与撤销日志共同提交。
    pub fn draft(&self, vault: &Path, reply: &str) -> Result<Update, CommandError> {
        let mut base = self.base.clone();
        let (name, body) = if !self.edited && !self.original.is_empty() {
            let (name, fresh) = self.material.render(reply, "", &self.date)?;
            (
                name,
                service::merge_generated(&self.original, &fresh, &self.date),
            )
        } else {
            self.material.render(reply, &self.original, &self.date)?
        };
        if base.hash.is_none() {
            base.path = AgentFiles::new(vault)?.study_path(&name)?;
        }
        Ok(Update {
            session: self.session.clone(),
            scope: self.scope.clone(),
            base,
            added: self.material.added.clone(),
            body,
        })
    }
}
