//! 每个资料项只编码一次，长会话交给分批器。稳定身份沿用旧版问答哈希，便于接续旧笔记。
use crate::{
    agent_models::{AgentMessage, AgentSession},
    agent_public_history::{study_display_text, study_sources},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Default)]
pub(in crate::agent_study) struct Material {
    pub added: Vec<String>,
    pub records: Vec<String>,
    pub dialogues: usize,
    pub words: usize,
    pub counts: [usize; 3],
    pub sources: BTreeSet<String>,
    pub observations: BTreeSet<String>,
}

/// 历史中明确的空引用代表整库，不能用空集包含关系将其归入局部资料。
fn allowed_turn(message: &AgentMessage, session: &AgentSession, scope: &[String]) -> bool {
    if scope.is_empty() {
        return true;
    }
    match message.data.get("selectedPaths") {
        Some(Value::Array(paths)) => {
            !paths.is_empty()
                && paths
                    .iter()
                    .all(|p| p.as_str().is_some_and(|s| scope.iter().any(|v| v == s)))
        }
        None => {
            !session.selected_paths.is_empty()
                && session.selected_paths.iter().all(|p| scope.contains(p))
        }
        _ => false,
    }
}

/// 只保留引用中实际讨论的原文和词典释义，忽略原始工具参数、路径外资料和任意回放。
fn evidence(
    sources: Vec<(&str, Value)>,
    question: &str,
    answer: &str,
) -> (Vec<Value>, BTreeSet<String>) {
    let mut excerpts = Vec::new();
    let mut links = BTreeSet::new();
    for (name, data) in sources {
        if name == "lookup_dictionary" {
            for row in data["results"].as_array().into_iter().flatten() {
                if row["found"] != true {
                    continue;
                }
                let Some(word) = row["word"].as_str() else {
                    continue;
                };
                if !answer.contains(word) && !question.contains(word) {
                    continue;
                }
                excerpts.push(json!({"word":study_display_text(word),"phonetic":row["phonetic"].as_str().map(study_display_text),"translation":row["translation"].as_str().map(study_display_text)}));
            }
            continue;
        }
        let Some(path) = data["path"].as_str().filter(|p| p.ends_with(".md")) else {
            continue;
        };
        let lines = data["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|line| line["text"].as_str())
            .map(str::trim)
            .filter(|line| {
                line.chars().take(4).count() >= 4
                    && (question.contains(line) || answer.contains(line))
            })
            .map(study_display_text)
            .collect::<Vec<_>>();
        if !lines.is_empty() {
            links.insert(path.to_owned());
            excerpts.push(json!({"excerpts": lines}));
        }
    }
    (excerpts, links)
}

impl Material {
    /// 聊天压缩不移动资料授权边界。只对已完成的问答结算，下一轮尚未作答的输入留待下次。
    pub fn collect(session: &AgentSession, seen: &BTreeSet<String>, scope: &[String]) -> Self {
        let mut material = Self::default();
        let mut known = seen.clone();
        let mut question = None;
        let mut receipts = Vec::new();
        let mut allowed = scope.is_empty();
        let start = if scope.is_empty() {
            0
        } else {
            session.scope_start()
        };
        let end = match session.completed_message_count {
            0 => session.messages.len(),
            n => n.min(session.messages.len()),
        };
        for m in &session.messages[start.min(end)..end] {
            if m.kind != "text" {
                let paths = m.data["path"].as_str().into_iter().chain(
                    m.data["paths"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                );
                for path in paths {
                    allowed &= scope.is_empty() || scope.iter().any(|s| s == path);
                }
                if allowed && question.is_some() && m.kind == "exchange" {
                    for (name, result) in study_sources(&m.data) {
                        if name == "read_note"
                            && !scope.is_empty()
                            && !result["path"]
                                .as_str()
                                .is_some_and(|path| scope.iter().any(|s| s == path))
                        {
                            allowed = false;
                            break;
                        }
                        receipts.push((name, result));
                    }
                }
                continue;
            }
            let text = m.content.trim();
            if m.role == "user" {
                allowed = allowed_turn(m, session, scope);
                question = Some(text);
                receipts.clear();
            } else if m.role == "assistant" && allowed && !text.is_empty() {
                let q = question.take().unwrap_or_default();
                let pair = json!([q, text]);
                let key = format!("{:x}", Sha256::digest(pair.to_string().as_bytes()));
                let sources = std::mem::take(&mut receipts);
                if known.insert(key.clone()) {
                    let (proof, paths) = evidence(sources, q, text);
                    let mut record = json!({"dialogue":pair});
                    if !proof.is_empty() {
                        record["references"] = Value::Array(proof);
                    }
                    material.sources.extend(paths);
                    material.added.push(key);
                    material.dialogues += 1;
                    material.records.push(record.to_string());
                }
            }
        }
        material
    }

    /// 统计使用本地已提交记录，完整题目与答案由分批器处理。
    pub fn review(
        &mut self,
        key: String,
        path: String,
        question: String,
        answer: String,
        rating: String,
    ) {
        let Some(index) = ["good", "hard", "again"].iter().position(|r| *r == rating) else {
            return;
        };
        self.added.push(key);
        self.counts[index] += 1;
        self.sources.insert(path);
        self.records.push(
            json!({"review":{"question":question,"reference":answer,"rating":rating}}).to_string(),
        );
    }

    /// 观察和查词均按本次快照去重，避免仅有学习记录更新时重复写入旧材料。
    pub fn observe(&mut self, seen: &BTreeSet<String>, rows: Vec<(String, String, bool)>) {
        for (key, json, word) in rows {
            if !seen.contains(&key) && self.observations.insert(key.clone()) {
                self.words += usize::from(word);
                self.added.push(key);
                self.records.push(json);
            }
        }
    }
}
