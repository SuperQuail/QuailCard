use super::{json, BTreeMap, CardRecord, Group, HistoryRecord, Options, Sort, Value};
use crate::scheduler;

#[derive(Default)]
struct Mean {
    sum: f64,
    count: usize,
}

impl Mean {
    /// 缺失样本不进入分母。
    fn add(&mut self, value: Option<f64>) {
        if let Some(value) = value {
            self.sum += value;
            self.count += 1;
        }
    }

    /// 无样本时报告空值。
    fn value(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum / self.count as f64)
    }
}

#[derive(Default)]
struct Summary {
    cards: usize,
    reviews: usize,
    again: usize,
    hard: usize,
    good: usize,
    last: Option<i64>,
    next: Option<i64>,
    duration: Mean,
    difficulty: Mean,
    stability: Mean,
    recall: Mean,
    path: Option<String>,
}

impl Summary {
    /// 当前排期按卡片等权，暂停与归档卡没有生效中的下次复习时间。
    fn add_card(&mut self, card: &CardRecord, now: i64) {
        let review = &card.review;
        self.cards += 1;
        if card.status == "active" {
            self.next = Some(self.next.map_or(review.due_at, |n| n.min(review.due_at)));
        }
        self.difficulty.add(Some(review.difficulty));
        self.stability.add(review.stability);
        self.recall.add(
            review
                .stability
                .zip(review.last_review_at)
                .map(|(s, last)| scheduler::retrievability(s, last, now)),
        );
    }

    /// 次数、遗忘、耗时和评分只计入窗口内发生的正式复习。
    fn add_record(&mut self, record: &HistoryRecord) {
        self.reviews += 1;
        self.last = Some(
            self.last
                .map_or(record.reviewed_at, |n| n.max(record.reviewed_at)),
        );
        self.duration.add(record.duration_ms.map(|ms| ms as f64));
        match record.result.as_str() {
            "again" => self.again += 1,
            "hard" => self.hard += 1,
            "good" => self.good += 1,
            _ => {}
        }
    }

    /// 实测保持率按非遗忘评分占比计算，与当前预测回忆率分开。
    fn retention(&self) -> Option<f64> {
        let known = self.again + self.hard + self.good;
        (known > 0).then(|| (self.hard + self.good) as f64 / known as f64)
    }

    /// 同分保留分组键顺序，保持率从低到高且无历史排末尾。
    fn sort_key(&self, sort: Sort) -> f64 {
        match sort {
            Sort::Difficulty => -self.difficulty.value().unwrap_or_default(),
            Sort::Lapses => -(self.again as f64),
            Sort::Retention => self.retention().unwrap_or(f64::INFINITY),
        }
    }

    /// 平均作答耗时与历史 durationMs 均以毫秒计。
    fn render(self) -> Value {
        json!({
            "cardCount": self.cards, "reviewCount": self.reviews, "lapses": self.again,
            "lastReview": self.last, "nextReview": self.next, "averageDuration": self.duration.value(),
            "durationUnit": "ms", "difficulty": self.difficulty.value(), "stability": self.stability.value(),
            "retrievability": self.recall.value(), "retention": self.retention(),
            "ratingDistribution": {"again": self.again, "hard": self.hard, "good": self.good}
        })
    }
}

/// 单卡与分组共用统计口径。
pub(super) fn single(card: &CardRecord, now: i64) -> Value {
    let mut summary = Summary::default();
    summary.add_card(card, now);
    for record in card.history.iter().filter(|r| r.reviewed_at <= now) {
        summary.add_record(record);
    }
    summary.render()
}

/// 无时间窗口时保留未学卡，指定窗口时只列出期间有复习的分组。
pub(super) fn group<'a>(
    cards: impl Iterator<Item = (&'a str, &'a CardRecord)>,
    opts: &Options,
    now: i64,
) -> Value {
    let mut groups = BTreeMap::<String, Summary>::new();
    for (path, card) in cards {
        let mut records = card
            .history
            .iter()
            .filter(|r| opts.contains(r, now))
            .peekable();
        if opts.days.is_some() && records.peek().is_none() {
            continue;
        }
        let key = match opts.group_by {
            Group::Card => card.id.as_str(),
            Group::Note => path,
            Group::Folder => path.rsplit_once('/').map_or("", |(dir, _)| dir),
            Group::Day => {
                let mut seen = std::collections::HashSet::new();
                for record in records {
                    let day = opts.day(record.reviewed_at);
                    let summary = groups.entry(date(day)).or_default();
                    if seen.insert(day) {
                        summary.add_card(card, now);
                    }
                    summary.add_record(record);
                }
                continue;
            }
        };
        let summary = groups.entry(key.to_owned()).or_default();
        if matches!(opts.group_by, Group::Card) {
            summary.path = Some(path.to_owned());
        }
        summary.add_card(card, now);
        for record in records {
            summary.add_record(record);
        }
    }
    let mut rows: Vec<_> = groups.into_iter().collect();
    if matches!(opts.group_by, Group::Day) {
        rows.reverse();
    }
    if let Some(sort) = opts.sort_by {
        rows.sort_by(|(_, a), (_, b)| a.sort_key(sort).total_cmp(&b.sort_key(sort)));
    }
    opts.page(rows, |(key, mut summary)| {
        let path = summary.path.take();
        let mut row = summary.render();
        match opts.group_by {
            Group::Card => {
                row["cardId"] = json!(key);
                row["notePath"] = json!(path);
            }
            Group::Note => row["notePath"] = json!(key),
            Group::Folder => row["folder"] = json!(key),
            Group::Day => row["day"] = json!(key),
        }
        row
    })
}

/// 以公历 400 年周期将当地 Unix 日序号换算成日期（Howard Hinnant 算法）。
fn date(day: i64) -> String {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}
