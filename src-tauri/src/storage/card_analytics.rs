//! 正式复习只读查询。只遍历调用方已授权的文档，不按卡片 ID 反查全库。
use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    card_records::{CardRecord, HistoryRecord},
    cards::CardState,
    now_timestamp,
};
use crate::error::CommandError;

mod stats;
#[cfg(test)]
mod tests;

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum Group {
    #[default]
    Card,
    Note,
    Folder,
    Day,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum Sort {
    Difficulty,
    Lapses,
    Retention,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Options {
    card_ids: Option<HashSet<String>>,
    card_id: Option<String>,
    days: Option<u32>,
    group_by: Group,
    sort_by: Option<Sort>,
    limit: Option<usize>,
    offset: usize,
    tz_offset_minutes: i64,
    include_answers: bool,
}

impl Options {
    /// 以 UTC 正向偏移划分当地自然日，极端旧时间戳也不会溢出。
    fn day(&self, timestamp: i64) -> i64 {
        timestamp
            .saturating_add(self.tz_offset_minutes * 60)
            .div_euclid(86_400)
    }

    /// 最近 N 天含今天，未指定时保留完整历史。
    fn contains(&self, record: &HistoryRecord, now: i64) -> bool {
        record.reviewed_at <= now
            && self
                .days
                .is_none_or(|days| self.day(record.reviewed_at) > self.day(now) - i64::from(days))
    }

    /// 分页发生在权限、时间筛选及全局排序之后。
    fn page<T>(&self, rows: Vec<T>, render: impl Fn(T) -> Value) -> Value {
        let total = rows.len();
        let limit = self.limit.unwrap_or(50);
        let items: Vec<_> = rows
            .into_iter()
            .skip(self.offset)
            .take(limit)
            .map(render)
            .collect();
        let start = self.offset.min(total);
        let end = start + items.len();
        json!({"total":total, "offset":start, "limit":limit, "items":items,
            "hasMore":end < total, "truncated":end < total, "nextOffset":(end < total).then_some(end)})
    }
}

/// 两种查询共用完全相同的授权边界。空授权或空 cardIds 都匹配零张卡片。
pub(super) fn query(
    name: &str,
    args: &Value,
    paths: &[String],
    state: &CardState,
) -> Result<Value, CommandError> {
    let opts: Options = serde_json::from_value(args.clone())
        .map_err(|_| CommandError::validation("复习查询参数无效"))?;
    if !matches!(opts.days, None | Some(1..=36500))
        || !(-720..=840).contains(&opts.tz_offset_minutes)
        || !matches!(opts.limit, None | Some(1..=200))
        || opts
            .card_ids
            .as_ref()
            .is_some_and(|ids| ids.len() > 500 || ids.iter().any(|id| id.trim().is_empty()))
        || opts.card_id.as_ref().is_some_and(|id| id.trim().is_empty())
    {
        return Err(CommandError::validation(
            "请检查卡片 ID、天数（1-36500）、分页大小（1-200）和时区偏移（-720 至 840）",
        ));
    }
    let allowed: HashSet<_> = paths.iter().map(String::as_str).collect();
    let now = now_timestamp();
    let cards = state
        .notes
        .iter()
        .filter(|(path, _)| allowed.contains(path.as_str()))
        .flat_map(|(path, cards)| cards.iter().map(move |card| (path.as_str(), card)))
        .filter(|(_, card)| {
            card.status != "trashed"
                && opts.card_id.as_ref().is_none_or(|id| id == &card.id)
                && opts
                    .card_ids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&card.id))
        });
    match name {
        "get_review_stats" => Ok(stats::group(cards, &opts, now)),
        "get_review_history" => {
            let mut rows = Vec::new();
            for (path, card) in cards {
                for record in card.history.iter().rev().filter(|r| opts.contains(r, now)) {
                    rows.push((path, card, record));
                }
            }
            rows.sort_by(|(_, _, a), (_, _, b)| {
                b.reviewed_at
                    .cmp(&a.reviewed_at)
                    .then_with(|| b.id.cmp(&a.id))
            });
            Ok(opts.page(rows, |(path, card, record)| {
                history(path, card, record, opts.include_answers)
            }))
        }
        _ => Err(CommandError::validation("未知复习查询")),
    }
}

/// 禁止展开原始 AI JSON、撤回快照或幂等键。旧记录绝不借用现卡内容。
fn history(path: &str, card: &CardRecord, record: &HistoryRecord, answers: bool) -> Value {
    let mut row = json!({
        "id":record.id, "cardId":card.id, "notePath":path, "cardVersion":record.card_version,
        "rating":record.result, "reviewedAt":record.reviewed_at, "ratedAt":record.rated_at,
        "durationMs":record.duration_ms, "scheduledDueAt":record.scheduled_due_at,
    });
    if answers {
        // 填空题题面可能直接含正确答案，题面快照也受显式授权保护。
        row["question"] = json!(record.question);
        row["userAnswer"] = json!(record.user_answer);
        row["referenceAnswer"] = json!(record.reference_answer);
        for key in ["hitPoints", "missingPoints"] {
            let points = record
                .ai_evaluation
                .as_ref()
                .and_then(|v| v.get(key))
                .and_then(Value::as_array)
                .filter(|items| items.iter().all(Value::is_string));
            row[key] = json!(points);
        }
    }
    row
}

/// list_cards 使用同一份全时段单卡统计，不返回回答内容。
pub(super) fn statistics(card: &CardRecord) -> Value {
    if card.status == "trashed" {
        return Value::Null;
    }
    stats::single(card, now_timestamp())
}
