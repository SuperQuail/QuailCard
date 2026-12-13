//! 组卷筛选（目录/标签/题型/错题本/考前突击）、防雪崩每日上限与 12 周学习热力图看板。

use rand::seq::SliceRandom;
use std::collections::{HashMap, HashSet};

use super::{card_records::CardRecord, now_timestamp, Storage};
use crate::{
    error::CommandError,
    models::{HeatmapDay, ReviewCard, ReviewQueueFilter, StudyDashboard},
};

/// 热力图展示天数：最近 12 周（84 天）。
const HEATMAP_DAYS: i64 = 84;
/// 成熟卡片（已牢记）的间隔天数阈值。
const MATURE_INTERVAL_DAYS: i64 = 21;

impl Storage {
    /// 按目录、标签、题型与复习模式（due / wrong / cram）拉取组卷队列，可选应用每日上限。
    pub async fn get_filtered_review_queue(
        &self,
        filter: ReviewQueueFilter,
    ) -> Result<Vec<ReviewCard>, CommandError> {
        let mode = filter.mode.trim().to_ascii_lowercase();
        if !matches!(
            mode.as_str(),
            "due" | "today" | "notes" | "cards" | "weak" | "wrong" | "new" | "random" | "cram"
        ) {
            return Err(CommandError::validation("不支持的复习模式"));
        }
        if (mode == "notes"
            && filter.paths.is_empty()
            && filter
                .note_path
                .as_deref()
                .is_none_or(|p| p.trim().is_empty()))
            || (mode == "cards" && filter.card_ids.is_empty())
            || filter.limit.is_some_and(|n| !(1..=200).contains(&n))
            || filter
                .paths
                .iter()
                .chain(&filter.card_ids)
                .any(|v| v.trim().is_empty())
        {
            return Err(CommandError::validation("复习范围或数量无效"));
        }
        let paths: HashSet<_> = filter.paths.iter().collect();
        let ids: HashMap<_, _> = filter
            .card_ids
            .iter()
            .enumerate()
            .rev()
            .map(|(i, id)| (id, i))
            .collect();
        let order = filter
            .order
            .as_deref()
            .filter(|order| *order != "default")
            .unwrap_or(match mode.as_str() {
                "due" | "today" => "due",
                "wrong" | "weak" => "weak",
                "random" => "random",
                "cards" => "input",
                _ => "source",
            });
        let now = now_timestamp();
        let offset_secs = clamp_tz_offset(filter.tz_offset_minutes);
        let today_day = local_day_index(now, offset_secs);
        let folder = filter
            .folder
            .as_deref()
            .map(|value| value.trim().trim_matches('/'))
            .filter(|value| !value.is_empty());
        let note_filter = filter
            .note_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let tag_filter = filter
            .tag
            .as_deref()
            .map(|value| value.trim().trim_start_matches('#'))
            .filter(|value| !value.is_empty());

        let tagged_notes: Option<HashSet<String>> = tag_filter.map(|target| {
            let needle = target.to_lowercase();
            self.inner
                .notes
                .snapshot()
                .into_iter()
                .filter(|entry| entry.tags.iter().any(|tag| tag.to_lowercase() == needle))
                .map(|entry| entry.path)
                .collect()
        });
        let kind_set: HashSet<String> = filter
            .kinds
            .iter()
            .map(|kind| kind.trim().to_ascii_lowercase())
            .filter(|kind| !kind.is_empty())
            .collect();

        let snapshot = self.inner.cards.snapshot_cards();
        let (today_reviewed, today_new_learned) =
            count_today_activity(&snapshot, today_day, offset_secs);

        let mut matched: Vec<(String, CardRecord)> = snapshot
            .into_iter()
            .filter(|(card_note, card)| {
                if card.status != "active"
                    || (!paths.is_empty() && !paths.contains(card_note))
                    || (!ids.is_empty() && !ids.contains_key(&card.id))
                {
                    return false;
                }
                if let Some(exact) = note_filter {
                    if card_note != exact {
                        return false;
                    }
                }
                if let Some(prefix) = folder {
                    let child = format!("{prefix}/");
                    if card_note != prefix && !card_note.starts_with(&child) {
                        return false;
                    }
                }
                if let Some(allowed) = &tagged_notes {
                    if !allowed.contains(card_note) {
                        return false;
                    }
                }
                if !kind_set.is_empty() && !matches_kind(&card.kind, &kind_set) {
                    return false;
                }
                match mode.as_str() {
                    "today" | "due" => card.review.due_at <= now,
                    "wrong" => is_wrong_card(card),
                    "weak" => {
                        is_wrong_card(card) || card.review.last_result.as_deref() == Some("hard")
                    }
                    "new" => card.review.scheduler_phase == "new",
                    "cram" | "notes" | "cards" | "random" => true,
                    _ => false,
                }
            })
            .collect();

        // 随机模式指定展示顺序时，先抽样再排序，避免总是截取同一批卡片。
        if mode == "random" && order != "random" {
            if let Some(limit) = filter.limit {
                matched.shuffle(&mut rand::thread_rng());
                matched.truncate(limit);
            }
        }
        match order {
            "due" => {
                matched.sort_by(|(left_note, left), (right_note, right)| {
                    phase_rank(&left.review.scheduler_phase)
                        .cmp(&phase_rank(&right.review.scheduler_phase))
                        .then_with(|| left.review.due_at.cmp(&right.review.due_at))
                        .then_with(|| left_note.cmp(right_note))
                        .then_with(|| left.position.cmp(&right.position))
                });
            }
            "difficulty" => {
                matched.sort_by(|(left_note, left), (right_note, right)| {
                    right
                        .review
                        .difficulty
                        .total_cmp(&left.review.difficulty)
                        .then_with(|| left_note.cmp(right_note))
                        .then_with(|| left.position.cmp(&right.position))
                        .then_with(|| left.id.cmp(&right.id))
                });
            }
            "weak" => {
                matched.sort_by(|(left_note, left), (right_note, right)| {
                    right
                        .review
                        .lapses
                        .cmp(&left.review.lapses)
                        .then_with(|| left.review.due_at.cmp(&right.review.due_at))
                        .then_with(|| left_note.cmp(right_note))
                        .then_with(|| left.position.cmp(&right.position))
                });
            }
            "source" => {
                matched.sort_by(|(left_note, left), (right_note, right)| {
                    left_note
                        .cmp(right_note)
                        .then_with(|| left.position.cmp(&right.position))
                });
            }
            "input" if !ids.is_empty() => matched.sort_by_key(|(_, card)| ids[&card.id]),
            "random" => matched.shuffle(&mut rand::thread_rng()),
            _ => return Err(CommandError::validation("复习顺序无效，input 需要 cardIds")),
        }
        if matches!(mode.as_str(), "due" | "today") && filter.apply_daily_limits {
            let limits = self.get_review_limits().await;
            matched = apply_limits(
                matched,
                limits.daily_new_limit,
                limits.daily_review_limit,
                today_new_learned,
                today_reviewed,
            );
        }
        if let Some(limit) = filter.limit {
            matched.truncate(limit);
        }

        Ok(matched
            .into_iter()
            .map(|(card_note, card)| ReviewCard {
                revision: super::card_edits::card_revision(&card),
                id: card.id,
                note_path: card_note,
                source_ref: card.source_ref,
                source: card.source,
                kind: card.kind,
                front: card.front,
                back: card.back,
                detail: card.detail,
                example: card.example,
                aliases: card.aliases,
                rubric_points: card.rubric_points,
                state: card.review.scheduler_phase,
                version: card.review.version,
            })
            .collect())
    }

    /// 汇总全局学习看板：今日完成量、连续学习天数、熟练度分布与近 12 周每日热力数据。
    pub async fn get_study_dashboard(
        &self,
        tz_offset_minutes: i32,
    ) -> Result<StudyDashboard, CommandError> {
        let now = now_timestamp();
        let offset_secs = clamp_tz_offset(tz_offset_minutes);
        let today_day = local_day_index(now, offset_secs);
        let limits = self.get_review_limits().await;
        let snapshot = self.inner.cards.snapshot_cards();

        let mut due_count = 0i64;
        let mut new_count = 0i64;
        let mut learning_count = 0i64;
        let mut young_count = 0i64;
        let mut mature_count = 0i64;
        let mut wrong_count = 0i64;
        let mut daily_counts: HashMap<i64, i64> = HashMap::new();
        let mut today_new_learned = 0i64;

        for (_, card) in &snapshot {
            for (idx, record) in card.history.iter().enumerate() {
                let day = local_day_index(record.reviewed_at, offset_secs);
                *daily_counts.entry(day).or_insert(0) += 1;
                // 卡片首次复习发生在今日即记为今日新学（与 prev_state=new 口径一致）。
                if day == today_day
                    && (idx == 0
                        || record
                            .prev_state
                            .as_ref()
                            .is_some_and(|prev| prev.scheduler_phase == "new"))
                {
                    today_new_learned += 1;
                }
            }
            if card.status != "active" {
                continue;
            }
            if card.review.due_at <= now {
                due_count += 1;
            }
            match card.review.scheduler_phase.as_str() {
                "new" => new_count += 1,
                "learning" | "relearning" => learning_count += 1,
                "review" if card.review.interval_days >= MATURE_INTERVAL_DAYS => mature_count += 1,
                "review" => young_count += 1,
                _ => new_count += 1,
            }
            if is_wrong_card(card) {
                wrong_count += 1;
            }
        }

        let today_reviewed = *daily_counts.get(&today_day).unwrap_or(&0);
        let streak_days = compute_streak(&daily_counts, today_day);
        let start_day = today_day - HEATMAP_DAYS + 1;
        let heatmap = (start_day..=today_day)
            .map(|day| HeatmapDay {
                date: format_civil_date(day),
                count: *daily_counts.get(&day).unwrap_or(&0),
            })
            .collect();

        Ok(StudyDashboard {
            due_count,
            total_cards: snapshot
                .iter()
                .filter(|(_, card)| matches!(card.status.as_str(), "active" | "suspended"))
                .count() as i64,
            today_reviewed,
            today_new_learned,
            streak_days,
            new_count,
            learning_count,
            young_count,
            mature_count,
            wrong_count,
            daily_new_limit: limits.daily_new_limit,
            daily_review_limit: limits.daily_review_limit,
            heatmap,
        })
    }
}

/// 统计今日已完成的总复习次数与新学卡片数。
fn count_today_activity(
    snapshot: &[(String, CardRecord)],
    today_day: i64,
    offset_secs: i64,
) -> (i64, i64) {
    let mut reviewed = 0i64;
    let mut new_learned = 0i64;
    for (_, card) in snapshot {
        for (idx, record) in card.history.iter().enumerate() {
            if local_day_index(record.reviewed_at, offset_secs) != today_day {
                continue;
            }
            reviewed += 1;
            if idx == 0
                || record
                    .prev_state
                    .as_ref()
                    .is_some_and(|prev| prev.scheduler_phase == "new")
            {
                new_learned += 1;
            }
        }
    }
    (reviewed, new_learned)
}

/// 按每日新卡上限与总复习上限截断到期队列（0 表示不限）。
fn apply_limits(
    cards: Vec<(String, CardRecord)>,
    daily_new_limit: u32,
    daily_review_limit: u32,
    today_new_learned: i64,
    today_reviewed: i64,
) -> Vec<(String, CardRecord)> {
    let mut new_remaining = if daily_new_limit == 0 {
        usize::MAX
    } else {
        (daily_new_limit as i64 - today_new_learned).max(0) as usize
    };
    let mut total_remaining = if daily_review_limit == 0 {
        usize::MAX
    } else {
        (daily_review_limit as i64 - today_reviewed).max(0) as usize
    };
    let mut selected = Vec::with_capacity(cards.len().min(total_remaining));
    for item in cards {
        if total_remaining == 0 {
            break;
        }
        let is_new = item.1.review.scheduler_phase == "new";
        if is_new {
            if new_remaining == 0 {
                continue;
            }
            new_remaining -= 1;
        }
        total_remaining -= 1;
        selected.push(item);
    }
    selected
}

/// 判断卡片是否属于顽固错题：发生过遗忘（lapses >= 1）或最近一次评分为 again。
fn is_wrong_card(card: &CardRecord) -> bool {
    card.review.lapses >= 1 || card.review.last_result.as_deref() == Some("again")
}

/// 题型过滤：兼容旧数据 `ai` 归入 `qa` 问答卡类别。
fn matches_kind(card_kind: &str, allowed: &HashSet<String>) -> bool {
    if allowed.contains(card_kind) {
        return true;
    }
    card_kind == "ai" && allowed.contains("qa")
}

/// 调度阶段排序权重：重学最先，新卡靠后。
fn phase_rank(phase: &str) -> i64 {
    match phase {
        "relearning" => 0,
        "learning" => 1,
        "review" => 2,
        _ => 3,
    }
}

/// 钳制时区偏移至合理范围（-12h ~ +14h）。
fn clamp_tz_offset(minutes: i32) -> i64 {
    i64::from(minutes.clamp(-720, 840)) * 60
}

/// 将 Unix 秒数换算为本地日序号（距 1970-01-01 的天数）。
fn local_day_index(timestamp: i64, offset_secs: i64) -> i64 {
    (timestamp + offset_secs).div_euclid(86_400)
}

/// 计算连续学习天数：今日已复习则含今日，否则从昨日起连续倒推。
fn compute_streak(daily_counts: &HashMap<i64, i64>, today_day: i64) -> i64 {
    let mut cursor = if daily_counts.get(&today_day).copied().unwrap_or(0) > 0 {
        today_day
    } else if daily_counts.get(&(today_day - 1)).copied().unwrap_or(0) > 0 {
        today_day - 1
    } else {
        return 0;
    };
    let mut streak = 0i64;
    while daily_counts.get(&cursor).copied().unwrap_or(0) > 0 {
        streak += 1;
        cursor -= 1;
    }
    streak
}

/// Howard Hinnant 算法：将 Unix 日序号无依赖转为 `YYYY-MM-DD`。
fn format_civil_date(days_since_epoch: i64) -> String {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::{CardInput, ReviewLimits, ReviewRating, SubmitReviewInput},
        storage::testutil,
    };

    fn make_card(note_path: &str, kind: &str, front: &str, back: &str) -> CardInput {
        CardInput {
            id: None,
            note_path: note_path.to_string(),
            source_ref: None,
            source: None,
            kind: kind.to_string(),
            front: front.to_string(),
            back: back.to_string(),
            detail: None,
            example: None,
            aliases: Vec::new(),
            rubric: Vec::new(),
        }
    }

    #[test]
    /// 日期算法精确对齐公历（含闰年与跨年边界）。
    fn civil_date_matches_calendar() {
        assert_eq!(format_civil_date(0), "1970-01-01");
        assert_eq!(format_civil_date(19_782), "2024-02-29");
    }

    #[tokio::test]
    /// 组卷支持按目录、标签、题型筛选，以及错题本、考前突击与每日上限截断。
    async fn filters_by_folder_tag_kind_mode_and_daily_limits() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        storage
            .upsert_note_index("面试/并发.md", "# 并发\n#高频", 1)
            .await
            .unwrap();
        storage
            .upsert_note_index("英语/词汇.md", "# 词汇", 1)
            .await
            .unwrap();

        let qa = storage
            .save_card(make_card(
                "面试/并发.md",
                "qa",
                "什么是 CAS？",
                "比较并交换",
            ))
            .await
            .unwrap();
        let cloze = storage
            .save_card(make_card(
                "面试/并发.md",
                "cloze",
                "volatile 保证 {{c1::可见性}}",
                "",
            ))
            .await
            .unwrap();
        let vocab = storage
            .save_card(make_card(
                "英语/词汇.md",
                "vocabulary",
                "短暂的",
                "ephemeral",
            ))
            .await
            .unwrap();

        // 按目录 + 题型筛选
        let only_cloze = storage
            .get_filtered_review_queue(ReviewQueueFilter {
                folder: Some("面试".into()),
                kinds: vec!["cloze".into()],
                mode: "cram".into(),
                ..ReviewQueueFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(only_cloze.len(), 1);
        assert_eq!(only_cloze[0].id, cloze.id);

        // 按标签筛选
        let by_tag = storage
            .get_filtered_review_queue(ReviewQueueFilter {
                tag: Some("#高频".into()),
                mode: "cram".into(),
                ..ReviewQueueFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(by_tag.len(), 2);

        // 模拟 qa 忘记一次 → 应进入错题本；且看板应统计 today_reviewed / streak_days / wrong_count
        storage
            .submit_review(SubmitReviewInput {
                card_id: qa.id.clone(),
                rating: ReviewRating::Again,
                expected_version: 0,
                idempotency_key: "k-wrong".into(),
            })
            .await
            .unwrap();
        let wrong = storage
            .get_filtered_review_queue(ReviewQueueFilter {
                mode: "wrong".into(),
                ..ReviewQueueFilter::default()
            })
            .await
            .unwrap();
        assert_eq!(wrong.len(), 1);
        assert_eq!(wrong[0].id, qa.id);

        // 每日新卡上限设为 1，今天已经新学了 qa（1张），因此 apply_daily_limits=true 时不再推送新卡。
        storage
            .set_review_limits(&ReviewLimits {
                daily_new_limit: 1,
                daily_review_limit: 10,
            })
            .await
            .unwrap();
        let capped = storage
            .get_filtered_review_queue(ReviewQueueFilter {
                mode: "due".into(),
                apply_daily_limits: true,
                ..ReviewQueueFilter::default()
            })
            .await
            .unwrap();
        assert!(capped.iter().all(|card| card.state != "new"));

        let dashboard = storage.get_study_dashboard(480).await.unwrap();
        assert_eq!(dashboard.total_cards, 3);
        assert_eq!(dashboard.today_reviewed, 1);
        assert_eq!(dashboard.streak_days, 1);
        assert_eq!(dashboard.wrong_count, 1);
        assert_eq!(dashboard.heatmap.len(), HEATMAP_DAYS as usize);
        assert_eq!(dashboard.heatmap.last().unwrap().count, 1);

        let scoped = ReviewQueueFilter {
            mode: "cards".into(),
            paths: vec!["面试/并发.md".into()],
            card_ids: vec![vocab.id.clone(), cloze.id.clone(), qa.id.clone()],
            limit: Some(1),
            ..Default::default()
        };
        let cards = storage
            .get_filtered_review_queue(scoped.clone())
            .await
            .unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, cloze.id);
        for (order, first) in [("default", &cloze.id), ("difficulty", &qa.id)] {
            let ordered = storage
                .get_filtered_review_queue(ReviewQueueFilter {
                    order: Some(order.into()),
                    ..scoped.clone()
                })
                .await
                .unwrap();
            assert_eq!(&ordered[0].id, first);
        }
        // 同难度按资料、位置稳定排序，调度难度优先于遗忘次数和输入顺序。
        {
            let mut state = storage.inner.cards.state.write().unwrap();
            for card in state.notes.values_mut().flatten() {
                card.review.difficulty = if card.id == vocab.id { 8.25 } else { 8.0 };
            }
        }
        let ordered = storage
            .get_filtered_review_queue(ReviewQueueFilter {
                order: Some("difficulty".into()),
                paths: vec![],
                limit: None,
                ..scoped.clone()
            })
            .await
            .unwrap();
        assert_eq!(
            ordered.iter().map(|card| &card.id).collect::<Vec<_>>(),
            vec![&vocab.id, &qa.id, &cloze.id]
        );
        for (mode, expected) in [("weak", 1), ("new", 1), ("notes", 2), ("random", 2)] {
            let cards = storage
                .get_filtered_review_queue(ReviewQueueFilter {
                    mode: mode.into(),
                    limit: None,
                    ..scoped.clone()
                })
                .await
                .unwrap();
            assert_eq!(cards.len(), expected);
            assert!(cards.iter().all(|card| card.note_path == "面试/并发.md"));
        }
        for mode in ["notes", "cards"] {
            assert!(storage
                .get_filtered_review_queue(ReviewQueueFilter {
                    mode: mode.into(),
                    ..Default::default()
                })
                .await
                .is_err());
        }
        {
            let mut state = storage.inner.cards.state.write().unwrap();
            for card in state.notes.values_mut().flatten() {
                card.status = if card.id == qa.id {
                    "archived"
                } else if card.id == cloze.id {
                    "suspended"
                } else {
                    "trashed"
                }
                .into();
            }
        }
        for mode in [
            "due", "today", "wrong", "weak", "new", "random", "cram", "cards", "notes",
        ] {
            assert!(storage
                .get_filtered_review_queue(ReviewQueueFilter {
                    mode: mode.into(),
                    ..scoped.clone()
                })
                .await
                .unwrap()
                .is_empty());
        }
        assert!(storage
            .get_review_queue(None, true)
            .await
            .unwrap()
            .is_empty());
        assert!(storage.search("CAS").await.unwrap().cards.is_empty());
        assert!(storage.search("ephemeral").await.unwrap().cards.is_empty());
        assert_eq!(storage.search("volatile").await.unwrap().cards.len(), 1);
        let dashboard = storage.get_study_dashboard(480).await.unwrap();
        assert_eq!(dashboard.total_cards, 1);
        assert_eq!(
            dashboard.due_count + dashboard.wrong_count + dashboard.new_count,
            0
        );
        assert_eq!(
            dashboard.learning_count + dashboard.young_count + dashboard.mature_count,
            0
        );
        assert_eq!(dashboard.heatmap.last().unwrap().count, 1);
    }
}
