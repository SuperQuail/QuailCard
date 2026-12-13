//! 按来源增量记录，禁止把协议回放、推理和整段私人聊天当成学习资料。
use super::*;
use crate::agent_models::AgentMessage;

/// 保存规范且去重的路径集合，任何无效引用都不能退化成全库。
pub(super) fn paths(scope: &[String]) -> Result<Vec<String>, CommandError> {
    let mut result = scope
        .iter()
        .map(|p| sanitize_agent_document(p))
        .collect::<Result<Vec<_>, _>>()?;
    result.sort();
    result.dedup();
    Ok(result)
}

#[path = "agent_progress_activity.rs"]
mod activity;
use crate::services::agent::learning_observation as learning;

/// 同主题追加保留顺序。超过上限时整批回滚，避免只写一半却提示成功。
fn append(target: &mut Vec<String>, extra: Vec<String>, field: &str) -> Result<(), CommandError> {
    for value in extra {
        let value = value.trim().to_owned();
        if target.contains(&value) {
            continue;
        }
        if target.len() >= 16 {
            return Err(CommandError::new(
                "LEARNING_INVALID_FIELD",
                format!("{field} 合并去重后超过 16 项，请精简后重试"),
            ));
        }
        target.push(value);
    }
    Ok(())
}

impl Ledger {
    /// 同一来源重试既不重复计数也不刷新最近时间。
    fn put(&mut self, mut row: LearningRecord) -> bool {
        if self.deleted.contains(&row.id) || self.edited.contains(&row.id) {
            return false;
        }
        if let Some(prev) = self.records.get(&row.id) {
            row.created_at = prev.created_at;
            row.updated_at = prev.updated_at;
            if prev == &row {
                return false;
            }
        } else {
            row.created_at = now_timestamp();
        }
        row.updated_at = now_timestamp();
        self.records.insert(row.id.clone(), row);
        true
    }
}

/// 一轮只保留一个自动生成的讲解停点，显式观察则按学科和知识点独立去重。
fn turn_key(session: &str, user: &str) -> String {
    hash(&format!("session:{session}:{user}"))
}

/// 取本轮实际读取的文档，未显式打开时回退本轮选择范围。
fn materials(session: &AgentSession, tail: &[AgentMessage]) -> Result<Vec<String>, CommandError> {
    let mut notes = paths(&session.selected_paths)?;
    for path in tail
        .iter()
        .filter(|m| m.kind == "note")
        .filter_map(|m| m.data["path"].as_str())
    {
        let path = sanitize_agent_document(path)?;
        if !notes.contains(&path) {
            notes.push(path);
        }
    }
    notes.sort();
    Ok(notes)
}

impl AgentFiles {
    /// 对当轮持久化来源复验，模型只可提交观察字段，不可声明成绩或路径。
    pub(in crate::storage::agent) fn observe_learning(
        &self,
        id: &str,
        request: &str,
        args: &Value,
    ) -> Result<(), CommandError> {
        let _session_guard = super::super::session_write_lock()?;
        let session = self.session(id).map_err(|_| activity::mismatch())?;
        learning::validate(args, false)?;
        let mut input: LearningRecord = serde_json::from_value(args.clone()).map_err(|_| {
            CommandError::new(
                "LEARNING_INVALID_FIELD",
                "请按工具定义填写学科、主题和观察数组",
            )
        })?;
        input.subject = input.subject.trim().into();
        input.topic = input.topic.trim().into();
        self.modify(|data| {
            if !data.enabled {
                return Err(learning::disabled());
            }
            let lesson = activity::derive(&session, request, data.scope_boundaries.get(id))?;
            let user = lesson.user;
            let fallback = turn_key(id, &user.id);
            // 沿用旧记录的身份，新增记录使用结构化指纹，避免学科或主题里的冒号造成碰撞。
            let legacy = hash(&format!(
                "observation:{id}:{}:{}:{}",
                user.id, input.subject, input.topic
            ));
            let key = if data
                .records
                .get(&legacy)
                .is_some_and(|r| r.subject == input.subject && r.topic == input.topic)
            {
                legacy.clone()
            } else {
                hash(&json!(["observation", id, user.id, input.subject, input.topic]).to_string())
            };
            let protected = [&fallback, &legacy, &key]
                .into_iter()
                .chain(
                    data.observations_by_turn
                        .get(&fallback)
                        .into_iter()
                        .flatten(),
                )
                .any(|k| data.deleted.contains(k) || data.edited.contains(k));
            if protected {
                return Err(CommandError::new(
                    "LEARNING_RECORD_PROTECTED",
                    "该轮记录已由用户修订或删除，请跳过，勿改写主题重试",
                ));
            }
            let mut row = data
                .records
                .get(&key)
                .cloned()
                .unwrap_or_else(|| LearningRecord {
                    id: key,
                    kind: "observation".into(),
                    subject: input.subject,
                    topic: input.topic,
                    session_id: id.into(),
                    ..Default::default()
                });
            row.source_message_ids = lesson.sources;
            row.related_notes = lesson.notes;
            append(&mut row.covered, input.covered, "covered")?;
            append(&mut row.difficulties, input.difficulties, "difficulties")?;
            append(&mut row.corrections, input.corrections, "corrections")?;
            append(&mut row.evidence, input.evidence, "evidence")?;
            append(&mut row.next_steps, input.next_steps, "nextSteps")?;
            row.status = row.observed_status();
            let removed = data.records.remove(&fallback).is_some();
            let indexed = data
                .observations_by_turn
                .entry(fallback)
                .or_default()
                .insert(row.id.clone());
            Ok(data.put(row) || removed || indexed)
        })
    }

    /// 只捕获已变化的交互块及本轮最后一段公开讲解，切换范围时不重标旧消息。
    pub(in crate::storage::agent) fn capture_learning(
        &self,
        previous: &AgentSession,
        session: &AgentSession,
    ) -> Result<(), CommandError> {
        if session.parent_session_id.is_some() {
            return Ok(());
        }
        let old = previous
            .messages
            .iter()
            .filter(|m| matches!(m.kind.as_str(), "review" | "drafts"))
            .map(|m| (&m.id, &m.data))
            .collect::<BTreeMap<_, _>>();
        let changed = session
            .messages
            .iter()
            .filter(|m| {
                matches!(m.kind.as_str(), "review" | "drafts")
                    && old.get(&m.id).copied() != Some(&m.data)
            })
            .collect::<Vec<_>>();
        // 授权扩大和取消选择不会移动历史游标，另存最后一个旧用户轮次的指纹。
        let boundary = (previous.selected_paths.iter().collect::<BTreeSet<_>>()
            != session.selected_paths.iter().collect::<BTreeSet<_>>())
        .then(|| {
            previous
                .messages
                .iter()
                .rev()
                .find(|m| m.kind == "text" && m.role == "user")
        })
        .flatten()
        .map(|m| hash(&m.id));
        let current = session
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user" && m.kind == "text")
            .and_then(|m| m.data["requestId"].as_str())
            .filter(|_| {
                session
                    .messages
                    .iter()
                    .rev()
                    .take_while(|m| m.role != "user")
                    .any(|m| {
                        m.kind == "text"
                            && m.role == "assistant"
                            && !previous.messages.iter().any(|p| p.id == m.id)
                    })
            });
        if current.is_none() && changed.is_empty() && boundary.is_none() {
            return Ok(());
        }
        self.modify(|data| {
            if !data.enabled {
                return Ok(false);
            }
            let mut dirty = false;
            if let Some(marker) = boundary {
                data.scope_boundaries.insert(session.id.clone(), marker);
                dirty = true;
            }
            let current = current.and_then(|request| {
                activity::derive(session, request, data.scope_boundaries.get(&session.id)).ok()
            });
            for message in changed {
                let d = &message.data;
                if message.kind == "review" {
                    reviews::snapshot(data, &session.id, &message.id, &d["progress"])?;
                    dirty = true;
                } else if let Some(path) = d["path"].as_str() {
                    let path = sanitize_agent_document(path)?;
                    let count = d["cards"].as_array().map_or(0, Vec::len);
                    let adopted = d["adoptedIds"].as_array().map_or(0, Vec::len);
                    let pending = d["adoptionResolved"] != true && adopted < count;
                    dirty |= data.put(LearningRecord {
                        id: hash(&format!("drafts:{}:{}", session.id, message.id)),
                        session_id: session.id.clone(),
                        source_message_ids: vec![message.id.clone()],
                        kind: "cards".into(),
                        topic: path.clone(),
                        subject: "生成卡片".into(),
                        related_notes: vec![path],
                        covered: vec![format!("生成 {count} 张，采纳 {adopted} 张")],
                        next_steps: if pending {
                            vec!["检查并采纳草稿".into()]
                        } else {
                            vec![]
                        },
                        status: "exposed".into(),
                        ..Default::default()
                    });
                }
            }
            if let Some(lesson) = current {
                let user = lesson.user;
                let key = turn_key(&session.id, &user.id);
                if let Some(ids) = data.observations_by_turn.get(&key).cloned() {
                    // 工具可先于公开回复。逐个补充这一轮的真实消息引用，不会重新创建已删除的记录。
                    for id in ids {
                        if let Some(mut row) = data.records.get(&id).cloned() {
                            row.source_message_ids.clone_from(&lesson.sources);
                            row.related_notes.clone_from(&lesson.notes);
                            dirty |= data.put(row);
                        }
                    }
                } else if lesson.opening
                    && !data.records.values().any(|r| {
                        r.kind == "observation"
                            && r.session_id == session.id
                            && r.source_message_ids.first() == Some(&user.id)
                    })
                {
                    let notes = lesson.notes;
                    if let Some(answer) = lesson.answer {
                        let text = answer.content.trim();
                        let topic = text
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .trim_start_matches('#')
                            .trim()
                            .chars()
                            .take(60)
                            .collect::<String>();
                        let stop = text
                            .lines()
                            .last()
                            .unwrap_or_default()
                            .chars()
                            .take(150)
                            .collect::<String>();
                        if !topic.is_empty() {
                            dirty |= data.put(LearningRecord {
                                id: key,
                                session_id: session.id.clone(),
                                source_message_ids: lesson.sources,
                                kind: "session".into(),
                                topic,
                                subject: "课堂讲解".into(),
                                related_notes: notes,
                                covered: vec![text.chars().take(200).collect()],
                                next_steps: vec![format!("从上次讲解末尾继续并验证理解：{stop}")],
                                status: "exposed".into(),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            Ok(dirty)
        })
    }

    /// 只接收本库文档；传入消息时必须能回溯至对应会话。
    pub(crate) fn record_learning_word(&self, input: LearningWord) -> Result<(), CommandError> {
        let session = input.session_id.unwrap_or_default();
        let message = input.message_id.unwrap_or_default();
        if !session.is_empty() || !message.is_empty() {
            let source = self.session(&session)?;
            if source.parent_session_id.is_some()
                || (!message.is_empty()
                    && !source
                        .messages
                        .iter()
                        .any(|m| m.id == message && m.kind == "text"))
            {
                return Err(CommandError::validation("查词来源无效"));
            }
        }
        let scope = input
            .source_path
            .into_iter()
            .map(|p| self.exists(&p))
            .collect::<Result<Vec<_>, _>>()?;
        self.capture_words(
            &scope,
            input.group_path.as_deref(),
            &[&input.word],
            &session,
            &message,
        )
    }
    /// 同一次查词重试去重，后续查询保留新的时间。关闭查词仍可记录用户主动收录。
    pub(in crate::storage::agent) fn capture_words(
        &self,
        scope: &[String],
        group: Option<&str>,
        words: &[&str],
        session: &str,
        message: &str,
    ) -> Result<(), CommandError> {
        if words.is_empty() {
            return Ok(());
        }
        let mut notes = paths(scope)?;
        if let Some(group) = group {
            let group = self.exists(group)?;
            if !group.to_ascii_lowercase().ends_with(".qword") {
                return Err(CommandError::validation("目标须为单词组"));
            }
            if !notes.contains(&group) {
                notes.push(group);
                notes.sort();
            }
        }
        self.modify(|data| {
            if !data.enabled || (!data.track_words && group.is_none()) {
                return Ok(false);
            }
            let mut dirty = false;
            for word in words {
                let word = word.trim();
                if !valid(word, 200) {
                    return Err(CommandError::validation("词条无效"));
                }
                let action = if group.is_some() {
                    "收录单词"
                } else {
                    "查询生词"
                };
                let at = if message.is_empty() {
                    now_timestamp() / 60
                } else {
                    0
                };
                let id = hash(
                    &json!([action, word.to_lowercase(), session, message, notes, at]).to_string(),
                );
                dirty |= data.put(LearningRecord {
                    id,
                    kind: "word".into(),
                    subject: "英语词汇".into(),
                    topic: word.into(),
                    status: "exposed".into(),
                    covered: vec![format!("{action} {word}")],
                    related_notes: notes.clone(),
                    session_id: session.into(),
                    source_message_ids: if message.is_empty() {
                        vec![]
                    } else {
                        vec![message.into()]
                    },
                    ..Default::default()
                });
            }
            Ok(dirty)
        })
    }
}
