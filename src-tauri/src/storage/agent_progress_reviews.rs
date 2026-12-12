//! 评分唯一来源是卡片历史。快照只补充轮次、队列和有幂等键对应的用户作答。
use super::*;
use crate::storage::{
    card_files::{card_relative_path, derive_note_path},
    card_records::{HistoryRecord, NoteCardsFile},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Snapshot {
    session: String,
    round: String,
    queue: Vec<(String, String)>,
    answers: BTreeMap<String, String>,
    updated: i64,
}

/// 幂等键最后两段为卡片和版本，去掉后得到复习轮次。
fn round(key: &str, card: &str) -> Option<String> {
    let (prefix, version) = key.rsplit_once(':')?;
    version.parse::<u64>().ok()?;
    let (run, id) = prefix.rsplit_once(':')?;
    (id == card).then(|| run.to_owned())
}

/// 不采信前端 stats、rating、completedIds 或题干。
pub(super) fn snapshot(
    data: &mut Ledger,
    session: &str,
    message: &str,
    progress: &Value,
) -> Result<(), CommandError> {
    let mut snap = Snapshot {
        session: session.into(),
        round: format!("{message}:0"),
        updated: now_timestamp(),
        ..Default::default()
    };
    for card in progress["queue"].as_array().into_iter().flatten() {
        if let (Some(id), Some(path)) = (card["id"].as_str(), card["notePath"].as_str()) {
            snap.queue.push((id.into(), sanitize_agent_document(path)?));
        }
    }
    for (i, item) in progress["historyStack"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let (Some(key), Some(card)) = (item["idempotencyKey"].as_str(), item["cardId"].as_str())
        else {
            continue;
        };
        if let Some(run) = round(key, card).filter(|s| s.starts_with(&format!("{message}:"))) {
            snap.round = run;
            if let Some(answer) = progress["outcomes"][i]["answer"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                snap.answers
                    .insert(hash(key), answer.chars().take(300).collect());
            }
        }
    }
    data.snapshots.insert(message.into(), snap);
    Ok(())
}

/// 只遍历受控卡片目录，跳过隔离区、Agent 内部文件和链接。限定范围时直接定位镜像。
fn sources(files: &AgentFiles, scope: &[String]) -> Result<Vec<String>, CommandError> {
    if !scope.is_empty() {
        return scope
            .iter()
            .map(|p| Ok(card_relative_path(p)?.to_string_lossy().replace('\\', "/")))
            .collect();
    }
    let mut stack = vec![".quailcard".to_string()];
    let mut paths = Vec::new();
    while let Some(dir) = stack.pop() {
        let path = files.vault.safe_path(&dir)?;
        if !path.is_dir() || path.canonicalize()? != path {
            continue;
        }
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') {
                continue;
            }
            let relative = format!("{dir}/{name}");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(relative);
            } else if kind.is_file()
                && name.ends_with(".json")
                && relative != ".quailcard/config.json"
            {
                paths.push(relative);
            }
        }
    }
    Ok(paths)
}

#[derive(Default)]
struct Batch {
    row: LearningRecord,
    done: BTreeSet<String>,
    stable: bool,
}
impl Batch {
    /// 一个文档的一轮为一个可删除的统计单元，不保存成绩副本。
    fn new(path: &str, run: &str, data: &Ledger) -> Self {
        let message = run.split(':').next().unwrap_or_default();
        let mut row = LearningRecord {
            id: hash(&format!("review:{run}:{path}")),
            kind: "review".into(),
            subject: "正式复习".into(),
            topic: path.into(),
            related_notes: vec![path.into()],
            review_results: Some(Results::default()),
            ..Default::default()
        };
        if let Some(snap) = data.snapshots.get(message) {
            row.session_id = snap.session.clone();
            row.source_message_ids.push(message.into());
        }
        Self {
            row,
            stable: true,
            ..Default::default()
        }
    }
    /// 保留每道题的最终档位和可用批改，稳定掌握要求同一张卡连续多次答对。
    fn add(
        &mut self,
        id: &str,
        front: &str,
        item: &HistoryRecord,
        streak: usize,
        snap: Option<&Snapshot>,
    ) {
        let row = &mut self.row;
        let stats = row.review_results.as_mut().unwrap();
        if stats.total == 0 {
            row.created_at = item.reviewed_at;
        }
        row.created_at = row.created_at.min(item.reviewed_at);
        row.updated_at = row.updated_at.max(item.reviewed_at);
        stats.total += 1;
        self.done.insert(id.into());
        self.stable &= streak >= 3;
        let question = front.chars().take(180).collect::<String>();
        if item.result == "good" {
            stats.remembered += 1;
        } else {
            if item.result == "again" {
                stats.forgot += 1;
            } else {
                stats.hard += 1;
            }
            row.difficulties.push(question.clone());
        }
        let mut evidence = format!("{} {} {}", item.reviewed_at, item.result, question);
        if let Some(answer) = snap.and_then(|s| s.answers.get(&hash(&item.idempotency_key))) {
            evidence.push_str(&format!(" 作答 {answer}"));
        }
        if let Some(feedback) = item
            .ai_evaluation
            .as_ref()
            .and_then(|v| v["feedback"].as_str())
        {
            evidence.push_str(&format!(
                " 批改 {}",
                feedback.chars().take(300).collect::<String>()
            ));
        }
        row.evidence.push(evidence);
    }
    /// 撤回后从第一张无评分卡恢复，不按旧快照完成数推断。
    fn finish(mut self, data: &Ledger) -> Option<LearningRecord> {
        let row = &mut self.row;
        if data.deleted.contains(&row.id) {
            return None;
        }
        let stats = row.review_results.as_ref()?;
        if stats.remaining > 0 {
            row.next_steps
                .push(format!("继续剩余 {} 张", stats.remaining));
        }
        if stats.hard + stats.forgot > 0 {
            row.next_steps.push("复习困难和遗忘的卡片".into());
        }
        row.status = if stats.hard + stats.forgot > 0 {
            "needsPractice"
        } else if stats.remaining > 0 || stats.total == 0 {
            "learning"
        } else if self.stable {
            "consolidated"
        } else {
            "proficient"
        }
        .into();
        row.corrections = data
            .review_corrections
            .get(&row.id)
            .cloned()
            .unwrap_or_default();
        Some(self.row)
    }
}

impl AgentFiles {
    /// 使用 vaultfs 复验文件位置，不能靠伪造 notePath 把其他范围的题目带进来。
    pub(super) fn review_rows(
        &self,
        data: &Ledger,
        scope: &[String],
    ) -> Result<Vec<LearningRecord>, CommandError> {
        let mut batches = BTreeMap::new();
        for relative in sources(self, scope)? {
            let path = self.vault.safe_path(&relative)?;
            let Some(file) = envelope::load_json::<NoteCardsFile>(&path, &CORRUPT)? else {
                continue;
            };
            if file.cards.is_empty() {
                continue;
            }
            let note = if file.note_path.is_empty() {
                derive_note_path(relative.trim_start_matches(".quailcard/"))
            } else {
                file.note_path
            };
            if (!scope.is_empty() && !scope.contains(&note))
                || sanitize_agent_document(&note).is_err()
                || card_relative_path(&note)?
                    .to_string_lossy()
                    .replace('\\', "/")
                    != relative
            {
                continue;
            }
            for card in file.cards {
                let mut streak = 0;
                for item in &card.history {
                    if !matches!(item.result.as_str(), "good" | "hard" | "again")
                        || data.paused_at.is_some_and(|s| item.reviewed_at >= s)
                        || data
                            .paused
                            .iter()
                            .any(|(a, b)| (*a..*b).contains(&item.reviewed_at))
                    {
                        continue;
                    }
                    streak = if item.result == "good" { streak + 1 } else { 0 };
                    let run = round(&item.idempotency_key, &card.id)
                        .unwrap_or_else(|| format!("day-{}", item.reviewed_at / 86400));
                    let snapshot = run.split(':').next().and_then(|id| data.snapshots.get(id));
                    let batch = batches
                        .entry((note.clone(), run.clone()))
                        .or_insert_with(|| Batch::new(&note, &run, data));
                    batch.add(&card.id, &card.front, item, streak, snapshot);
                }
            }
        }
        for snap in data.snapshots.values() {
            for (index, (id, note)) in snap.queue.iter().enumerate() {
                if !scope.is_empty() && !scope.contains(note) {
                    continue;
                }
                let batch = batches
                    .entry((note.clone(), snap.round.clone()))
                    .or_insert_with(|| Batch::new(note, &snap.round, data));
                if !batch.done.contains(id) {
                    let row = &mut batch.row;
                    let stats = row.review_results.as_mut().unwrap();
                    if stats.remaining == 0 {
                        row.next_steps
                            .push(format!("从队列第 {} 张恢复", index + 1));
                    }
                    stats.remaining += 1;
                    if stats.total == 0 {
                        row.created_at = snap.updated;
                        row.updated_at = snap.updated;
                    }
                }
            }
        }
        Ok(batches
            .into_values()
            .filter_map(|batch| batch.finish(data))
            .collect())
    }
}
