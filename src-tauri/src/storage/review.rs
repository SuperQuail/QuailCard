//! 复习提交：幂等、乐观锁与调度更新，全部在卡片文件内原子完成。

use uuid::Uuid;

use super::{
    card_files::{lock_write, persist_cards, require_root},
    card_records::{HistoryRecord, ReviewStateRecord},
    now_timestamp, Storage,
};
use crate::{
    error::CommandError,
    models::{
        AiEvaluationContext, OverrideReviewRatingInput, ReviewProgress, StudyStats,
        SubmitReviewInput, UndoReviewInput,
    },
    scheduler::{self, ReviewState},
};

/// 学习统计使用的滚动窗口：最近 7 天。
/// 原 SQLite 版按本地时区自然周统计；文件版改用滚动窗口避免引入时区依赖，
/// 两者的"本周完成率"语义差异仅体现在窗口边界上。
const WEEKLY_WINDOW_SECONDS: i64 = 7 * 86_400;

impl Storage {
    /// 旧提交夹具不含作答与耗时，用来验证历史兼容性。
    #[cfg(test)]
    pub async fn submit_review(
        &self,
        input: SubmitReviewInput,
    ) -> Result<ReviewProgress, CommandError> {
        self.submit_review_with_evaluation(input, None).await
    }

    /// 兼容仅提供判定原文的旧测试夹具。
    #[cfg(test)]
    pub async fn submit_review_with_evaluation(
        &self,
        input: SubmitReviewInput,
        evaluation_json: Option<&str>,
    ) -> Result<ReviewProgress, CommandError> {
        let answer = crate::models::AnsweredReviewInput {
            expected_revision: Some(
                self.get_ai_evaluation_context(&input.card_id)
                    .await?
                    .card_version,
            ),
            review: input,
            user_answer: None,
            duration_ms: None,
        };
        self.submit_answered_review(answer, evaluation_json).await
    }

    /// 先持久化候选副本再发布到内存。AI 判定期间若题面变化，拒绝把回答关联到新版。
    pub(crate) async fn submit_answered_review(
        &self,
        answer: crate::models::AnsweredReviewInput,
        evaluation_json: Option<&str>,
    ) -> Result<ReviewProgress, CommandError> {
        let input = answer.review;
        validate_review_input(&input)?;
        if answer
            .user_answer
            .as_ref()
            .is_some_and(|s| s.chars().count() > 8_000)
        {
            return Err(CommandError::validation("回答不能超过 8,000 个字符"));
        }
        let mut state = lock_write(&self.inner.cards.state)?;
        let root = require_root(&state)?;
        let Some(note_path) = state.card_note.get(&input.card_id).cloned() else {
            return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
        };
        let mut cards = state.notes.get(&note_path).cloned().unwrap_or_default();
        let progress = {
            let Some(card) = cards.iter_mut().find(|card| card.id == input.card_id) else {
                return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
            };
            require_active(card)?;
            if let Some(recorded) = state.idempotency.get(&input.idempotency_key) {
                if recorded != &input.card_id {
                    return Err(CommandError::validation("幂等键已被其他卡片使用"));
                }
                return Ok(card.to_progress());
            }
            let revision = super::card_edits::card_revision(card);
            if card.review.version != input.expected_version
                || answer.expected_revision != Some(revision)
            {
                return Err(CommandError::new(
                    "REVIEW_CONFLICT",
                    "卡片状态已在其他会话更新，请刷新队列",
                ));
            }
            let now = now_timestamp();
            let prev_state = card.review.clone();
            let current = to_scheduler_state(&card.review);
            let progress = scheduler::calculate_next_state(&current, input.rating, now);
            let scheduled_due_at = card.review.due_at;
            card.review = build_review_state(&current, &progress, input.rating, now);
            card.updated_at = now;
            card.history.push(HistoryRecord {
                id: Uuid::now_v7().to_string(),
                result: input.rating.as_str().to_string(),
                scheduled_due_at,
                reviewed_at: now,
                rated_at: Some(now),
                duration_ms: answer.duration_ms,
                card_version: Some(revision),
                question: Some(card.front.clone()),
                reference_answer: Some(card.back.clone()),
                user_answer: answer.user_answer,
                idempotency_key: input.idempotency_key.clone(),
                ai_evaluation: evaluation_json
                    .map(serde_json::from_str)
                    .transpose()
                    .map_err(|_| CommandError::validation("判定记录无效"))?,
                prev_state: Some(prev_state),
            });
            progress
        };
        persist_cards(&root, &note_path, &cards)?;
        state.notes.insert(note_path, cards);
        state
            .idempotency
            .insert(input.idempotency_key, input.card_id);
        Ok(progress)
    }

    /// 撤回卡片最近一次匹配幂等键的复习提交，恢复提交前调度快照并释放幂等键。
    pub async fn undo_last_review(
        &self,
        input: UndoReviewInput,
    ) -> Result<ReviewProgress, CommandError> {
        validate_card_key(&input.card_id, &input.idempotency_key)?;
        let mut state = lock_write(&self.inner.cards.state)?;
        let root = require_root(&state)?;
        let Some(note_path) = state.card_note.get(&input.card_id).cloned() else {
            return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
        };
        // 撤回也先编辑副本，磁盘失败不能提前清掉原分数和幂等键。
        let mut cards = state.notes.get(&note_path).cloned().unwrap_or_default();
        let restored = {
            let Some(card) = cards.iter_mut().find(|card| card.id == input.card_id) else {
                return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
            };
            require_active(card)?;
            let matches_last = card
                .history
                .last()
                .is_some_and(|record| record.idempotency_key == input.idempotency_key);
            if !matches_last {
                return Err(CommandError::new(
                    "REVIEW_UNDO_UNAVAILABLE",
                    "只能撤回最近一次复习记录",
                ));
            }
            let Some(prev_state) = card
                .history
                .last()
                .and_then(|record| record.prev_state.clone())
            else {
                return Err(CommandError::new(
                    "REVIEW_UNDO_UNAVAILABLE",
                    "该记录缺少撤回快照",
                ));
            };
            card.history.pop();
            card.review = prev_state;
            card.updated_at = now_timestamp();
            card.to_progress()
        };
        persist_cards(&root, &note_path, &cards)?;
        state.notes.insert(note_path, cards);
        state.idempotency.remove(&input.idempotency_key);
        Ok(restored)
    }

    /// 调整卡片最近一次复习评分：按提交前快照重算调度，保留原幂等键与 AI 判定记录。
    pub async fn override_last_review_rating(
        &self,
        input: OverrideReviewRatingInput,
    ) -> Result<ReviewProgress, CommandError> {
        validate_card_key(&input.card_id, &input.idempotency_key)?;
        let mut state = lock_write(&self.inner.cards.state)?;
        let root = require_root(&state)?;
        let Some(note_path) = state.card_note.get(&input.card_id).cloned() else {
            return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
        };
        let mut cards = state.notes.get(&note_path).cloned().unwrap_or_default();
        let (changed, progress) = {
            let Some(card) = cards.iter_mut().find(|card| card.id == input.card_id) else {
                return Err(CommandError::new("CARD_NOT_FOUND", "卡片不存在"));
            };
            require_active(card)?;
            let Some(last) = card.history.last_mut() else {
                return Err(CommandError::new(
                    "REVIEW_UNDO_UNAVAILABLE",
                    "没有可调整的复习记录",
                ));
            };
            if last.idempotency_key != input.idempotency_key {
                return Err(CommandError::new(
                    "REVIEW_UNDO_UNAVAILABLE",
                    "只能调整最近一次复习评分",
                ));
            }
            if last.result == input.rating.as_str() {
                (false, card.to_progress())
            } else {
                let Some(prev_state) = last.prev_state.as_ref() else {
                    return Err(CommandError::new(
                        "REVIEW_UNDO_UNAVAILABLE",
                        "该记录缺少重算快照",
                    ));
                };
                let base = to_scheduler_state(prev_state);
                let reviewed_at = last.reviewed_at;
                let progress = scheduler::calculate_next_state(&base, input.rating, reviewed_at);
                last.result = input.rating.as_str().to_string();
                last.rated_at = Some(now_timestamp());
                card.review = build_review_state(&base, &progress, input.rating, reviewed_at);
                card.updated_at = now_timestamp();
                (true, progress)
            }
        };
        if changed {
            persist_cards(&root, &note_path, &cards)?;
            state.notes.insert(note_path, cards);
        }
        Ok(progress)
    }

    /// 获取卡片最新调度进度。
    pub async fn get_review_progress(&self, card_id: &str) -> Result<ReviewProgress, CommandError> {
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储状态锁失效"))?;
        self.progress_of(&state, card_id)
    }

    /// 从读取锁内查询卡片进度。
    fn progress_of(
        &self,
        state: &super::cards::CardState,
        card_id: &str,
    ) -> Result<ReviewProgress, CommandError> {
        let note_path = state
            .card_note
            .get(card_id)
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
        state
            .notes
            .get(note_path)
            .and_then(|cards| cards.iter().find(|card| card.id == card_id))
            .map(|card| card.to_progress())
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))
    }

    /// 读取单题 AI 判定所需的权威上下文。
    pub async fn get_ai_evaluation_context(
        &self,
        card_id: &str,
    ) -> Result<AiEvaluationContext, CommandError> {
        self.with_card(card_id, |card| AiEvaluationContext {
            schedule_version: card.review.version,
            card_version: super::card_edits::card_revision(card),
            question: card.front.clone(),
            reference_answer: card.back.clone(),
            rubric_points: card.rubric_points.clone(),
        })
        .await
    }

    /// 查询已经提交的 AI 判定 JSON，并检查幂等键归属。
    pub async fn get_recorded_ai_evaluation(
        &self,
        idempotency_key: &str,
        card_id: &str,
    ) -> Result<Option<String>, CommandError> {
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储状态锁失效"))?;
        let Some(recorded_card) = state.idempotency.get(idempotency_key) else {
            return Ok(None);
        };
        if recorded_card != card_id {
            return Err(CommandError::validation("幂等键已被其他卡片使用"));
        }
        let note_path = state
            .card_note
            .get(card_id)
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
        let card = state
            .notes
            .get(note_path)
            .and_then(|cards| cards.iter().find(|card| card.id == card_id))
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
        require_active(card)?;
        let evaluation = card
            .history
            .iter()
            .rev()
            .find(|record| record.idempotency_key == idempotency_key)
            .and_then(|record| record.ai_evaluation.clone());
        match evaluation {
            Some(value) => serde_json::to_string(&value)
                .map(Some)
                .map_err(|error| CommandError::new("SERIALIZATION_ERROR", error.to_string())),
            None => Err(CommandError::validation("幂等键已用于普通复习")),
        }
    }

    /// 汇总全局到期数量、卡片总数与最近 7 天完成量。
    pub async fn get_study_stats(&self) -> Result<StudyStats, CommandError> {
        let now = now_timestamp();
        // 评分后频繁刷新，只读取计数，避免复制全库的题面和作答快照。
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储状态锁失效"))?;
        let (mut due_count, mut total_cards, mut weekly_completed_count) = (0_i64, 0_i64, 0_i64);
        for card in state.notes.values().flatten() {
            if card.status == "trashed" {
                continue;
            }
            if matches!(card.status.as_str(), "active" | "suspended") {
                total_cards += 1;
            }
            if card.status == "active" && card.review.due_at <= now {
                due_count += 1;
            }
            weekly_completed_count += card
                .history
                .iter()
                .filter(|record| (now - WEEKLY_WINDOW_SECONDS..=now).contains(&record.reviewed_at))
                .count() as i64;
        }
        let total = weekly_completed_count + due_count;
        let weekly_completion_rate = if total > 0 {
            Some((weekly_completed_count * 100 / total).clamp(0, 100))
        } else {
            None
        };
        Ok(StudyStats {
            due_count,
            total_cards,
            weekly_completion_rate,
            weekly_completed_count,
        })
    }

    /// 在读锁内访问单张卡片，统一卡片缺失错误。
    async fn with_card<T>(
        &self,
        card_id: &str,
        visitor: impl FnOnce(&super::card_records::CardRecord) -> T,
    ) -> Result<T, CommandError> {
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储状态锁失效"))?;
        let note_path = state
            .card_note
            .get(card_id)
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
        state
            .notes
            .get(note_path)
            .and_then(|cards| cards.iter().find(|card| card.id == card_id))
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))
            .and_then(|card| {
                require_active(card)?;
                Ok(visitor(card))
            })
    }
}

/// 队列加载后状态仍可能改变，评分时须再次检查。
fn require_active(card: &super::card_records::CardRecord) -> Result<(), CommandError> {
    if card.status != "active" {
        return Err(CommandError::new(
            "CARD_NOT_ACTIVE",
            "卡片当前不可复习，请刷新队列",
        ));
    }
    Ok(())
}

/// 把持久化调度状态转换为调度器领域快照。
fn to_scheduler_state(record: &ReviewStateRecord) -> ReviewState {
    ReviewState {
        repetitions: record.repetitions,
        lapses: record.lapses,
        total_reviews: record.total_reviews,
        version: record.version,
        stability: record.stability,
        difficulty: record.difficulty,
        last_review_at: record.last_review_at,
        scheduler_phase: record.scheduler_phase.clone(),
        learning_step: record.learning_step,
    }
}

/// 根据调度器计算结果构造待持久化的调度状态。
fn build_review_state(
    current: &ReviewState,
    progress: &ReviewProgress,
    rating: crate::models::ReviewRating,
    reviewed_at: i64,
) -> ReviewStateRecord {
    ReviewStateRecord {
        due_at: progress.due_at,
        interval_days: progress.interval_days,
        repetitions: progress.repetitions,
        lapses: progress.lapses,
        total_reviews: progress.total_reviews,
        last_result: Some(rating.as_str().to_string()),
        version: progress.version,
        stability: progress.stability,
        difficulty: progress.difficulty,
        last_review_at: Some(reviewed_at),
        scheduler_phase: progress.scheduler_phase.clone(),
        learning_step: scheduler::next_learning_step(current, rating),
    }
}

/// 校验评分输入中的幂等键和卡片标识。
fn validate_review_input(input: &SubmitReviewInput) -> Result<(), CommandError> {
    validate_card_key(&input.card_id, &input.idempotency_key)
}

/// 校验卡片标识与幂等键非空且在允许长度内。
fn validate_card_key(card_id: &str, idempotency_key: &str) -> Result<(), CommandError> {
    if card_id.trim().is_empty() || idempotency_key.trim().is_empty() || idempotency_key.len() > 200
    {
        return Err(CommandError::validation("卡片 ID 和幂等键不能为空"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testutil;
    use super::*;
    use crate::models::{CardInput, ReviewRating};

    /// 创建测试卡片输入。
    fn test_card() -> CardInput {
        CardInput {
            id: None,
            note_path: "测试/笔记.md".to_string(),
            source_ref: None,
            source: None,
            kind: "qa".to_string(),
            front: "问题".to_string(),
            back: "答案".to_string(),
            detail: None,
            example: None,
            aliases: Vec::new(),
            rubric: Vec::new(),
        }
    }

    /// 创建复习提交输入。
    fn review_input(card_id: &str, version: i64, key: &str) -> SubmitReviewInput {
        SubmitReviewInput {
            card_id: card_id.to_string(),
            rating: ReviewRating::Good,
            expected_version: version,
            idempotency_key: key.to_string(),
        }
    }

    #[tokio::test]
    /// AI 判定内容与复习调度在同一次提交后均可恢复。
    async fn records_ai_evaluation_with_review() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage
            .save_card(test_card())
            .await
            .expect("保存测试卡片失败");
        let evaluation = r#"{"isCorrect":true,"feedback":"正确","missingPoints":[],"suggestedAnswer":"","progress":null}"#;
        let progress = storage
            .submit_review_with_evaluation(
                review_input(&card.id, 0, "ai-review-key"),
                Some(evaluation),
            )
            .await
            .expect("提交 AI 判定失败");
        assert_eq!(progress.version, 1);
        // 判定原文以 JSON 值保存，往返会规范化键序，因此比较解析值而非字节。
        let recorded = storage
            .get_recorded_ai_evaluation("ai-review-key", &card.id)
            .await
            .expect("读取 AI 判定失败")
            .expect("判定记录应存在");
        let recorded_value: serde_json::Value =
            serde_json::from_str(&recorded).expect("判定应为有效 JSON");
        let expected_value: serde_json::Value =
            serde_json::from_str(evaluation).expect("判定原文应为有效 JSON");
        assert_eq!(recorded_value, expected_value);
        assert_eq!(
            storage
                .get_ai_evaluation_context(&card.id)
                .await
                .expect("读取 AI 上下文失败")
                .rubric_points,
            Vec::<String>::new()
        );
    }

    #[tokio::test]
    async fn both_queues_reject_answers_after_content_only_edit() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.unwrap();
        let queue = storage.get_review_queue(None, true).await.unwrap();
        let filtered = storage
            .get_filtered_review_queue(crate::models::ReviewQueueFilter {
                mode: "cards".into(),
                card_ids: vec![card.id.clone()],
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(queue[0].revision, card.revision);
        assert_eq!(filtered[0].revision, card.revision);
        {
            let mut state = lock_write(&storage.inner.cards.state).unwrap();
            state.notes.get_mut(&card.note_path).unwrap()[0].front = "新版题干".into();
        }
        for (old, evaluation) in [(&queue[0], None), (&filtered[0], Some("{}"))] {
            let input = crate::models::AnsweredReviewInput {
                review: review_input(&old.id, old.version, "stale"),
                expected_revision: Some(old.revision),
                user_answer: Some("原答案".into()),
                duration_ms: None,
            };
            let error = storage
                .submit_answered_review(input, evaluation)
                .await
                .unwrap_err();
            assert_eq!(error.code, "REVIEW_CONFLICT");
        }
        assert!(storage.inner.cards.snapshot_cards()[0].1.history.is_empty());
    }

    #[tokio::test]
    /// 真实命令输入兼容旧调用，重试不能改写已经持久化的答案与用时。
    async fn captures_answer_once_and_checks_content_revision() {
        use crate::models::AnsweredReviewInput;
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.unwrap();
        let context = storage.get_ai_evaluation_context(&card.id).await.unwrap();
        let input = || {
            serde_json::from_value::<AnsweredReviewInput>(serde_json::json!({
                "cardId": card.id, "rating":"good", "expectedVersion":0,
                "expectedRevision": context.card_version,
                "idempotencyKey":"answer", "userAnswer":"实际作答", "durationMs":750
            }))
            .unwrap()
        };
        let mut stale = input();
        stale.expected_revision = Some(context.card_version ^ 1);
        let error = storage
            .submit_answered_review(stale, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "REVIEW_CONFLICT");
        storage.submit_answered_review(input(), None).await.unwrap();
        {
            let mut state = lock_write(&storage.inner.cards.state).unwrap();
            state.notes.get_mut(&card.note_path).unwrap()[0].front = "新版题干".into();
        }
        let mut retry = input();
        retry.user_answer = None;
        retry.duration_ms = Some(2000);
        let progress = storage.submit_answered_review(retry, None).await.unwrap();
        assert_eq!(progress.total_reviews, 1);
        let snapshot = storage.inner.cards.snapshot_cards();
        let records = &snapshot[0].1.history;
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].question.as_deref(), Some("问题"));
        assert_eq!(records[0].reference_answer.as_deref(), Some("答案"));
        assert_eq!(records[0].user_answer.as_deref(), Some("实际作答"));
        assert_eq!(records[0].card_version, Some(context.card_version));
        assert_eq!(records[0].rated_at, Some(records[0].reviewed_at));
        assert_eq!(records[0].duration_ms, Some(750));
    }

    #[tokio::test]
    /// 排期仅对活动卡生效，暂停和归档仍保留过去的成绩。
    async fn rejects_inactive_reviews_and_preserves_past_scores() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.unwrap();
        storage
            .submit_review(review_input(&card.id, 0, "first"))
            .await
            .unwrap();
        for (status, total, completed) in
            [("suspended", 1, 1), ("archived", 0, 1), ("trashed", 0, 0)]
        {
            {
                let mut state = lock_write(&storage.inner.cards.state).unwrap();
                let target = &mut state.notes.get_mut(&card.note_path).unwrap()[0];
                target.status = status.into();
                target.review.due_at = 0;
            }
            for key in ["first", "second"] {
                let error = storage
                    .submit_review(review_input(&card.id, 1, key))
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "CARD_NOT_ACTIVE");
            }
            assert!(storage.get_ai_evaluation_context(&card.id).await.is_err());
            let stats = storage.get_study_stats().await.unwrap();
            assert_eq!(
                (
                    stats.due_count,
                    stats.total_cards,
                    stats.weekly_completed_count
                ),
                (0, total, completed)
            );
        }
        assert_eq!(storage.inner.cards.snapshot_cards()[0].1.history.len(), 1);
    }

    #[tokio::test]
    /// 同一幂等键重复提交返回当前进度且不追加历史。
    async fn idempotent_replay_returns_progress() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.expect("保存卡片失败");
        let first = storage
            .submit_review(review_input(&card.id, 0, "key-1"))
            .await
            .expect("首次提交失败");
        let replay = storage
            .submit_review(review_input(&card.id, 99, "key-1"))
            .await
            .expect("幂等重放失败");
        assert_eq!(first.version, replay.version);
    }

    #[tokio::test]
    /// 幂等键被其他卡片占用时直接拒绝。
    async fn rejects_key_reused_by_other_card() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let first = storage.save_card(test_card()).await.expect("保存卡片失败");
        let mut second = test_card();
        second.front = "另一题".to_string();
        let second = storage.save_card(second).await.expect("保存卡片失败");
        storage
            .submit_review(review_input(&first.id, 0, "shared-key"))
            .await
            .expect("首次提交失败");
        let error = storage
            .submit_review(review_input(&second.id, 0, "shared-key"))
            .await
            .expect_err("跨卡片复用应被拒绝");
        assert_eq!(error.code, "VALIDATION_ERROR");
    }

    #[tokio::test]
    /// 版本不匹配时返回复习冲突。
    async fn version_conflict_is_reported() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.expect("保存卡片失败");
        let error = storage
            .submit_review(review_input(&card.id, 7, "key-2"))
            .await
            .expect_err("过期版本应冲突");
        assert_eq!(error.code, "REVIEW_CONFLICT");
    }

    #[tokio::test]
    /// 全新存储没有凭空产生的完成率，复习后统计更新。
    async fn review_updates_stats() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let empty = storage.get_study_stats().await.expect("查询统计失败");
        assert_eq!(empty.weekly_completion_rate, None);
        assert_eq!(empty.due_count, 0);
        let card = storage.save_card(test_card()).await.expect("保存卡片失败");
        let before = storage.get_study_stats().await.expect("查询统计失败");
        assert_eq!(before.due_count, 1);
        assert_eq!(before.total_cards, 1);
        storage
            .submit_review(review_input(&card.id, 0, "stats-key"))
            .await
            .expect("提交复习失败");
        let stats = storage.get_study_stats().await.expect("查询统计失败");
        assert_eq!(stats.weekly_completed_count, 1);
        assert!(stats.weekly_completion_rate.is_some());
    }

    #[tokio::test]
    /// 撤回最近一次提交会恢复提交前调度快照、版本并释放幂等键，允许重新评分。
    async fn undo_last_review_restores_state_and_releases_key() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.expect("保存卡片失败");
        let submitted = storage
            .submit_review(review_input(&card.id, 0, "undo-key"))
            .await
            .expect("首次提交失败");
        assert_eq!(submitted.version, 1);
        assert_eq!(submitted.total_reviews, 1);

        let restored = storage
            .undo_last_review(UndoReviewInput {
                card_id: card.id.clone(),
                idempotency_key: "undo-key".to_string(),
            })
            .await
            .expect("撤回复习失败");
        assert_eq!(restored.version, 0);
        assert_eq!(restored.total_reviews, 0);
        assert_eq!(restored.scheduler_phase, "new");

        // 幂等键已释放，重新使用同键与恢复后的版本再次提交应成功。
        let resubmitted = storage
            .submit_review(SubmitReviewInput {
                card_id: card.id.clone(),
                rating: ReviewRating::Hard,
                expected_version: restored.version,
                idempotency_key: "undo-key".to_string(),
            })
            .await
            .expect("撤回后重新提交失败");
        assert_eq!(resubmitted.version, 1);
        assert_eq!(resubmitted.total_reviews, 1);
    }

    #[tokio::test]
    /// AI 判定后协同改档会按原快照重算调度，并完整保留原 AI 判定 JSON。
    async fn override_last_review_rating_recomputes_and_keeps_evaluation() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let card = storage.save_card(test_card()).await.expect("保存卡片失败");
        let evaluation = r#"{"isCorrect":false,"feedback":"漏了一个要点","missingPoints":["边界条件"],"suggestedAnswer":"答案","progress":null}"#;
        let first = storage
            .submit_review_with_evaluation(
                SubmitReviewInput {
                    card_id: card.id.clone(),
                    rating: ReviewRating::Again,
                    expected_version: 0,
                    idempotency_key: "ai-override-key".to_string(),
                },
                Some(evaluation),
            )
            .await
            .expect("提交 AI 判定失败");
        assert_eq!(first.lapses, 1);

        let adjusted = storage
            .override_last_review_rating(OverrideReviewRatingInput {
                card_id: card.id.clone(),
                idempotency_key: "ai-override-key".to_string(),
                rating: ReviewRating::Hard,
            })
            .await
            .expect("调整评分失败");
        assert_eq!(adjusted.lapses, 0);
        assert_eq!(adjusted.version, 1);
        assert_eq!(adjusted.interval_days, 1);

        let recorded = storage
            .get_recorded_ai_evaluation("ai-override-key", &card.id)
            .await
            .expect("读取 AI 判定失败");
        assert!(recorded.is_some());
    }
}
