//! 会话消息级操作（单条删除与分支创建）：维护授权边界、摘要与完成游标不变量。
use super::*;
use crate::agent_models::{AgentInput, AgentMessage, AgentRegenerateInput};
use crate::models::GenerationImage;

#[cfg(test)]
#[path = "agent_messages_tests.rs"]
mod tests;

const BRANCH_SUFFIX: &str = " · 分支";

/// 生成去重且有界长度的分支标题，避免多次分叉后不断堆叠后缀。
fn branch_title(source_title: &str) -> String {
    let base = source_title
        .trim()
        .strip_suffix(BRANCH_SUFFIX)
        .unwrap_or(source_title.trim())
        .trim();
    let head = if base.is_empty() { "新会话" } else { base };
    let clipped: String = head.chars().take(27).collect();
    format!("{clipped}{BRANCH_SUFFIX}")
}

impl AgentFiles {
    /// 仅移除指定单条已落盘消息，同步修正授权边界、摘要游标和完成计数。
    ///
    /// 契约：仅允许根会话调用，不影响 Vault 笔记、卡片与复习历史；不触发学习观察捕获。
    pub(crate) fn delete_message(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<AgentSession, CommandError> {
        let _guard = session_write_lock()?;
        let mut session = self.session(session_id)?;
        if session.parent_session_id.is_some() {
            return Err(CommandError::validation("子会话不支持删除消息"));
        }
        let index = session
            .messages
            .iter()
            .position(|message| message.id == message_id)
            .ok_or_else(|| CommandError::validation("消息不存在"))?;
        if session.messages[index].kind == "running" {
            return Err(CommandError::validation("正在处理中的消息不能删除"));
        }
        // 先固化旧版授权边界，防止删除或清空摘要后意外回退暴露历史。
        session.normalize_scope_boundary();
        if session.scope_through.as_deref() == Some(message_id) {
            session.scope_through = if index > 0 {
                Some(session.messages[index - 1].id.clone())
            } else {
                None
            };
        }
        let summary_idx = session
            .summary_through
            .as_deref()
            .filter(|id| !id.is_empty())
            .and_then(|id| session.messages.iter().position(|m| m.id == id));
        if summary_idx.is_some_and(|summary_end| index <= summary_end) {
            session.summary.clear();
            session.summary_through = None;
        }
        if index < session.completed_message_count {
            session.completed_message_count -= 1;
        }
        session.messages.remove(index);
        session.completed_message_count =
            session.completed_message_count.min(session.messages.len());
        session.context_usage = None;
        if session.messages.is_empty() {
            session.title = "新会话".into();
            session.summary.clear();
            session.summary_through = None;
            session.scope_through = None;
            session.goal = None;
            session.plan = Default::default();
        }
        session.updated_at = now_timestamp();
        self.write_session_locked(&session)?;
        Ok(crate::agent_public_history::project(session))
    }

    /// 从指定消息处（含该消息）分叉为新的独立顶级会话，原会话保持不变。
    ///
    /// 契约：不继承原会话进行中的 Goal/Plan/子代理与旧用量，严格保留授权边界隔离。
    pub(crate) fn branch_session(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<AgentSession, CommandError> {
        let _guard = session_write_lock()?;
        let mut source = self.session(session_id)?;
        if source.parent_session_id.is_some() {
            return Err(CommandError::validation("子会话不支持创建分支"));
        }
        let cut = source
            .messages
            .iter()
            .position(|message| message.id == message_id)
            .ok_or_else(|| CommandError::validation("消息不存在"))?;
        if source.messages[cut].kind == "running" {
            return Err(CommandError::validation("正在处理中的消息不能创建分支"));
        }
        source.normalize_scope_boundary();
        let source_scope_idx = source
            .scope_through
            .as_deref()
            .and_then(|id| source.messages.iter().rposition(|m| m.id == id));
        let source_summary_idx = source
            .summary_through
            .as_deref()
            .filter(|id| !id.is_empty() && !source.summary.is_empty())
            .and_then(|id| source.messages.iter().position(|m| m.id == id));

        let kept: Vec<(usize, AgentMessage)> = source.messages[..=cut]
            .iter()
            .enumerate()
            .filter(|(_, m)| !matches!(m.kind.as_str(), "running" | "plan"))
            .map(|(idx, m)| (idx, m.clone()))
            .collect();
        if kept.is_empty() {
            return Err(CommandError::validation("当前消息位置无法创建分支"));
        }

        let scope_through = if source.scope_through.is_some() {
            match source_scope_idx {
                Some(boundary) if boundary <= cut => kept
                    .iter()
                    .rev()
                    .find(|(idx, _)| *idx <= boundary)
                    .map(|(_, m)| m.id.clone()),
                // 截断点位于原收窄边界之前或边界已失效：保守封住全部分支前缀，防止越权读旧历史。
                _ => kept.last().map(|(_, m)| m.id.clone()),
            }
        } else {
            None
        };

        let (summary, summary_through) = match source_summary_idx {
            Some(summary_end)
                if summary_end <= cut
                    && source
                        .summary_through
                        .as_deref()
                        .is_some_and(|id| kept.iter().any(|(_, m)| m.id == id)) =>
            {
                (source.summary.clone(), source.summary_through.clone())
            }
            _ => (String::new(), None),
        };

        let completed_message_count = if source.completed_message_count == 0 {
            kept.len()
        } else {
            kept.iter()
                .filter(|(idx, _)| *idx < source.completed_message_count)
                .count()
        };

        let branch = AgentSession {
            format_version: 1,
            id: Uuid::now_v7().to_string(),
            title: branch_title(&source.title),
            updated_at: now_timestamp(),
            messages: kept.into_iter().map(|(_, m)| m).collect(),
            summary,
            summary_through,
            scope_through,
            context_usage: None,
            selected_paths: source.selected_paths,
            write_scope: Vec::new(),
            parent_session_id: None,
            delegation_depth: 0,
            completed_message_count,
            children: Vec::new(),
            goal: None,
            plan: Default::default(),
            branched_from_session_id: Some(source.id),
            branched_from_message_id: Some(message_id.to_string()),
        };
        self.write_session_locked(&branch)?;
        Ok(crate::agent_public_history::project(branch))
    }

    /// 定位目标消息所属的用户轮次，截断该轮旧回复及之后消息并准备新一轮执行。
    ///
    /// 契约：保留原用户消息正文、图片与范围内引用；收窄资料范围时封住该轮之前历史并清理越权引用。
    pub(crate) fn prepare_regenerate(
        &self,
        input: &AgentRegenerateInput,
        validated_paths: &[String],
    ) -> Result<(AgentSession, AgentInput), CommandError> {
        let _guard = session_write_lock()?;
        let mut session = self.session(&input.session_id)?;
        if session.parent_session_id.is_some() {
            return Err(CommandError::validation("子会话不支持重新生成"));
        }
        if session
            .messages
            .iter()
            .any(|message| message.data["requestId"] == input.request_id)
        {
            return Err(CommandError::new(
                "AGENT_ALREADY_HANDLED",
                "此消息已处理，请查看会话历史",
            ));
        }
        let target_idx = session
            .messages
            .iter()
            .position(|message| message.id == input.message_id)
            .ok_or_else(|| CommandError::validation("消息不存在"))?;
        if session.messages[target_idx].kind == "running" {
            return Err(CommandError::validation("正在处理中的消息不能重新生成"));
        }
        session.normalize_scope_boundary();
        let scope_start = session.scope_start();
        if target_idx < scope_start {
            return Err(CommandError::validation(
                "该消息超出当前资料范围，无法重新生成",
            ));
        }
        let user_idx = (scope_start..=target_idx)
            .rev()
            .find(|&idx| {
                let msg = &session.messages[idx];
                msg.role == "user" && msg.kind == "text"
            })
            .ok_or_else(|| CommandError::validation("找不到对应的用户提问，无法重新生成"))?;

        let summary_idx = session
            .summary_through
            .as_deref()
            .filter(|id| !id.is_empty())
            .and_then(|id| session.messages.iter().position(|m| m.id == id));
        let narrowed = !validated_paths.is_empty()
            && (session.selected_paths.is_empty()
                || !session
                    .selected_paths
                    .iter()
                    .all(|path| validated_paths.contains(path)));

        session.messages.truncate(user_idx + 1);
        if narrowed {
            if user_idx > 0 {
                let boundary = session.messages[user_idx - 1].id.clone();
                session.scope_through = Some(boundary.clone());
                session.summary_through = Some(boundary);
                session.summary = AgentSession::SCOPE_NOTICE.into();
            } else {
                session.summary.clear();
                session.summary_through = None;
            }
            if let Some(map) = session.messages[user_idx].data.as_object_mut() {
                map.remove("quote");
            }
        } else if session.summary_through.is_some()
            && summary_idx.is_none_or(|summary_end| summary_end >= user_idx)
        {
            session.summary.clear();
            session.summary_through = None;
        }

        session.completed_message_count = session.completed_message_count.min(user_idx);
        session.context_usage = None;

        let (content, images) = {
            let user = &mut session.messages[user_idx];
            if !user.data.is_object() {
                user.data = json!({});
            }
            user.data["requestId"] = json!(input.request_id);
            let images: Vec<GenerationImage> =
                serde_json::from_value(user.data["images"].clone()).unwrap_or_default();
            (user.content.clone(), images)
        };

        session.messages.push(AgentMessage {
            id: Uuid::now_v7().to_string(),
            role: "assistant".into(),
            kind: "running".into(),
            content: "正在处理".into(),
            data: Value::Null,
        });
        session.selected_paths = validated_paths.to_vec();
        session.updated_at = now_timestamp();
        self.write_session_locked(&session)?;

        let rebuilt = AgentInput {
            session_id: session.id.clone(),
            request_id: input.request_id.clone(),
            content,
            provider_id: input.provider_id.clone(),
            selected_paths: validated_paths.to_vec(),
            images,
            quote_message_id: None,
        };
        Ok((session, rebuilt))
    }
}
