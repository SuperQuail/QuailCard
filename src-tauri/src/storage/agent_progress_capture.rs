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

/// 不取用户自由文本做自动摘要，仅识别明确教学请求的公开回答。
fn lesson(text: &str) -> bool {
    [
        "学习",
        "讲解",
        "解释",
        "练习",
        "复习",
        "怎么解",
        "教我",
        "知识点",
        "推导",
        "举例",
        "是什么",
        "语法",
        "例题",
        "解题",
        "背诵",
        "explain ",
        "teach me",
    ]
    .iter()
    .any(|s| text.contains(s))
}

/// 合并同一来源的补充观察，纠正历史保留原有顺序。
fn append(target: &mut Vec<String>, extra: Vec<String>) {
    for value in extra {
        if !target.contains(&value) && target.len() < 16 {
            target.push(value);
        }
    }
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

/// 只引用当前用户轮次和公开讲解；后台工具的自由输入不是来源。
fn turn(session: &AgentSession) -> Option<(&AgentMessage, &[AgentMessage])> {
    let index = session
        .messages
        .iter()
        .rposition(|m| m.kind == "text" && m.role == "user")?;
    Some((&session.messages[index], &session.messages[index + 1..]))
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
        let session = self.session(id)?;
        let invalid = || CommandError::validation("缺少可核实的学习来源或学习内容");
        let (user, tail) = turn(&session).ok_or_else(invalid)?;
        if session.parent_session_id.is_some()
            || request.is_empty()
            || user.data["requestId"] != request
            || user.content.trim().is_empty()
        {
            return Err(invalid());
        }
        let input: LearningRecord = serde_json::from_value(args.clone()).map_err(|_| invalid())?;
        input.validate()?;
        if [
            &input.covered,
            &input.difficulties,
            &input.corrections,
            &input.evidence,
            &input.next_steps,
        ]
        .iter()
        .all(|v| v.is_empty())
        {
            return Err(invalid());
        }
        let notes = materials(&session, tail)?;
        let mut sources = vec![user.id.clone()];
        let visible = tail
            .iter()
            .filter(|m| m.kind == "text" && m.role == "assistant")
            .collect::<Vec<_>>();
        if !lesson(&user.content)
            && !user.content.contains(&input.topic)
            && !visible.iter().any(|m| m.content.contains(&input.topic))
            && notes.is_empty()
        {
            return Err(invalid());
        }
        sources.extend(visible.iter().map(|m| m.id.clone()));
        let key = hash(&format!(
            "observation:{id}:{}:{}:{}",
            user.id,
            input.subject.trim(),
            input.topic.trim()
        ));
        self.modify(|data| {
            if !data.enabled {
                return Err(CommandError::validation("自动学习记忆已关闭"));
            }
            if data.deleted.contains(&key) || data.edited.contains(&key) {
                return Err(CommandError::validation("该来源已由用户修改或删除"));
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
                    related_notes: notes,
                    session_id: id.into(),
                    ..Default::default()
                });
            row.source_message_ids = sources;
            append(&mut row.covered, input.covered);
            append(&mut row.difficulties, input.difficulties);
            append(&mut row.corrections, input.corrections);
            append(&mut row.evidence, input.evidence);
            append(&mut row.next_steps, input.next_steps);
            row.status = row.observed_status();
            let fallback = hash(&format!("session:{id}:{}", user.id));
            if !data.edited.contains(&fallback) {
                data.records.remove(&fallback);
            }
            Ok(data.put(row))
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
        let current = turn(session).filter(|(user, tail)| {
            lesson(&user.content)
                && tail.iter().any(|m| {
                    m.kind == "text"
                        && m.role == "assistant"
                        && !m.content.trim().is_empty()
                        && !previous.messages.iter().any(|p| p.id == m.id)
                })
        });
        if current.is_none() && changed.is_empty() {
            return Ok(());
        }
        self.modify(|data| {
            if !data.enabled {
                return Ok(false);
            }
            let mut dirty = false;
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
            if let Some((user, tail)) = current {
                let key = hash(&format!("session:{}:{}", session.id, user.id));
                if !data.records.values().any(|r| {
                    r.kind == "observation"
                        && r.session_id == session.id
                        && r.source_message_ids.contains(&user.id)
                }) {
                    let notes = materials(session, tail)?;
                    if let Some(answer) = tail.iter().rev().find(|m| {
                        m.kind == "text" && m.role == "assistant" && !m.content.trim().is_empty()
                    }) {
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
                                source_message_ids: vec![user.id.clone(), answer.id.clone()],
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
