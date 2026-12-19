use super::*;
use crate::{
    agent_autonomy_models::{Goal, Plan},
    agent_models::{AgentContextUsage, AgentMessage},
    services::subagents::ChildRepository,
    storage::testutil::TempDir,
};

/// 构造文本消息，便于验证删除与分支对游标及边界的影响。
fn text_msg(id: &str, role: &str, content: &str) -> AgentMessage {
    AgentMessage {
        id: id.into(),
        role: role.into(),
        kind: "text".into(),
        content: content.into(),
        data: Value::Null,
    }
}

/// 在临时知识库中创建并持久化指定会话，返回文件仓库和会话 ID。
fn seed_session(session: AgentSession) -> (TempDir, AgentFiles, String) {
    let dir = TempDir::new();
    let files = AgentFiles::new(dir.path()).unwrap();
    let created = files.create_session().unwrap();
    let mut stored = session;
    stored.id = created.id.clone();
    stored.format_version = 1;
    files.save_session(&stored).unwrap();
    (dir, files, created.id)
}

#[test]
/// 删除单条消息保持其余顺序、扣减完成计数、清空旧用量；全部删空后复位标题与目标。
fn delete_message_updates_counts_and_resets_when_empty() {
    let mut session = AgentSession {
        title: "微积分复习".into(),
        messages: vec![
            text_msg("u1", "user", "第一问"),
            text_msg("a1", "assistant", "第一答"),
            text_msg("u2", "user", "第二问"),
        ],
        completed_message_count: 2,
        context_usage: Some(AgentContextUsage {
            input_tokens: 1200,
            ..Default::default()
        }),
        goal: Some(Goal {
            objective: "完成复习".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    session.plan.revision = 2;
    let (_dir, files, id) = seed_session(session);

    let after = files.delete_message(&id, "a1").unwrap();
    let ids: Vec<&str> = after.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["u1", "u2"]);
    assert_eq!(after.completed_message_count, 1);
    assert!(after.context_usage.is_none());
    assert_eq!(after.title, "微积分复习");

    files.delete_message(&id, "u1").unwrap();
    let empty = files.delete_message(&id, "u2").unwrap();
    assert!(empty.messages.is_empty());
    assert_eq!(empty.title, "新会话");
    assert_eq!(empty.completed_message_count, 0);
    assert!(empty.goal.is_none());
    assert_eq!(empty.plan.revision, 0);
}

#[test]
/// 删除正好命中 scope_through 的消息时，边界回移到前一条存活消息，绝不泄露边界前内容。
fn delete_message_preserves_scope_boundary_without_leaking_revoked_history() {
    let session = AgentSession {
        title: "范围隔离".into(),
        selected_paths: vec!["b.md".into()],
        messages: vec![
            text_msg("u0", "user", "旧范围秘密"),
            text_msg("a0", "assistant", "边界消息"),
            text_msg("u1", "user", "新范围问题"),
            text_msg("a1", "assistant", "新范围回答"),
        ],
        scope_through: Some("a0".into()),
        completed_message_count: 4,
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    let updated = files.delete_message(&id, "a0").unwrap();
    assert_eq!(updated.scope_through.as_deref(), Some("u0"));
    assert_eq!(updated.scope_start(), 1);
    assert_eq!(updated.messages[updated.scope_start()].id, "u1");

    // 再删掉仅剩的边界前消息 u0 后，已无任何旧历史，scope_through 才可安全置空。
    let cleared = files.delete_message(&id, "u0").unwrap();
    assert!(cleared.scope_through.is_none());
    assert_eq!(cleared.scope_start(), 0);
    assert_eq!(cleared.messages[0].id, "u1");
}

#[test]
/// 删除位于摘要游标内或游标后的消息时，分别清理过期摘要与保留有效摘要。
fn delete_message_clears_summary_only_when_deleted_inside_summarized_prefix() {
    let session = AgentSession {
        title: "摘要测试".into(),
        messages: vec![
            text_msg("u1", "user", "旧问题"),
            text_msg("a1", "assistant", "旧回答"),
            text_msg("u2", "user", "新问题"),
            text_msg("a2", "assistant", "新回答"),
        ],
        summary: "包含旧问题与旧回答".into(),
        summary_through: Some("a1".into()),
        completed_message_count: 4,
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    // 删游标之后的消息：摘要保持不变。
    let kept = files.delete_message(&id, "a2").unwrap();
    assert_eq!(kept.summary, "包含旧问题与旧回答");
    assert_eq!(kept.summary_through.as_deref(), Some("a1"));

    // 删游标之前的消息：清空可能残留已删内容的旧摘要。
    let cleared = files.delete_message(&id, "u1").unwrap();
    assert!(cleared.summary.is_empty());
    assert!(cleared.summary_through.is_none());
}

#[test]
/// 创建分支截取截至目标消息的历史，重置 Goal/Plan/用量，原会话保持原样且分支标题不堆叠后缀。
fn branch_session_truncates_history_and_isolates_state() {
    let plan = Plan {
        revision: 3,
        ..Default::default()
    };
    let session = AgentSession {
        title: "线代专题".into(),
        selected_paths: vec!["math.md".into()],
        messages: vec![
            text_msg("u1", "user", "第一问"),
            AgentMessage {
                id: "p1".into(),
                role: "assistant".into(),
                kind: "plan".into(),
                content: "计划".into(),
                data: Value::Null,
            },
            text_msg("a1", "assistant", "第一答"),
            text_msg("u2", "user", "第二问"),
            text_msg("a2", "assistant", "第二答"),
        ],
        summary: "包含第二问的旧摘要".into(),
        summary_through: Some("u2".into()),
        completed_message_count: 5,
        context_usage: Some(AgentContextUsage {
            input_tokens: 999,
            ..Default::default()
        }),
        goal: Some(Goal {
            objective: "原目标".into(),
            ..Default::default()
        }),
        plan,
        children: vec![Uuid::now_v7().to_string()],
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    let branch = files.branch_session(&id, "a1").unwrap();
    assert_ne!(branch.id, id);
    assert_eq!(branch.title, "线代专题 · 分支");
    assert_eq!(
        branch.branched_from_session_id.as_deref(),
        Some(id.as_str())
    );
    assert_eq!(branch.branched_from_message_id.as_deref(), Some("a1"));
    let ids: Vec<&str> = branch.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["u1", "a1"]);
    assert_eq!(branch.completed_message_count, 2);
    assert_eq!(branch.selected_paths, vec!["math.md"]);
    // 原 summary_through 位于截断点之后，必须清空以防泄露未来内容。
    assert!(branch.summary.is_empty());
    assert!(branch.summary_through.is_none());
    assert!(branch.goal.is_none());
    assert_eq!(branch.plan.revision, 0);
    assert!(branch.children.is_empty());
    assert!(branch.context_usage.is_none());

    // 二次分支不堆叠 "· 分支 · 分支"。
    let second = files.branch_session(&branch.id, "u1").unwrap();
    assert_eq!(second.title, "线代专题 · 分支");

    // 原会话完整保留且顶级列表可见所有分支。
    let original = files.session(&id).unwrap();
    assert_eq!(original.messages.len(), 5);
    assert_eq!(files.sessions().unwrap().len(), 3);
}

#[test]
/// 在原收窄边界之前创建分支时，保守封住分支历史以防沿用窄范围时泄露旧内容。
fn branch_before_scope_boundary_keeps_pre_boundary_history_sealed() {
    let session = AgentSession {
        title: "边界分支".into(),
        selected_paths: vec!["only-b.md".into()],
        messages: vec![
            text_msg("u0", "user", "读过 a.md"),
            text_msg("a0", "assistant", "a.md 结论"),
            text_msg("u1", "user", "收窄后"),
        ],
        scope_through: Some("a0".into()),
        completed_message_count: 3,
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    let branch = files.branch_session(&id, "u0").unwrap();
    assert_eq!(branch.scope_through.as_deref(), Some("u0"));
    assert_eq!(branch.scope_start(), branch.messages.len());
}

#[test]
/// 子会话拒绝删除消息或创建分支。
fn child_session_rejects_delete_and_branch() {
    let (_dir, files, parent_id) = seed_session(AgentSession::default());
    let child_id = Uuid::now_v7().to_string();
    let child = AgentSession {
        format_version: 1,
        id: child_id.clone(),
        title: "子任务".into(),
        parent_session_id: Some(parent_id),
        delegation_depth: 1,
        messages: vec![text_msg("c1", "user", "任务")],
        completed_message_count: 1,
        ..Default::default()
    };
    files.create(&child).unwrap();

    assert!(files.delete_message(&child_id, "c1").is_err());
    assert!(files.branch_session(&child_id, "c1").is_err());
}

#[test]
/// 重新生成最新或更早回复时倒回至对应用户消息，保留原图片与引用，清理过期摘要与后续轮次。
fn prepare_regenerate_rewinds_to_user_turn_and_preserves_input() {
    let mut user2 = text_msg("u2", "user", "解释这张图");
    user2.data = json!({
        "requestId": "old-req",
        "images": [{"name": "a.png", "mimeType": "image/png", "dataBase64": "YWJj"}],
        "quote": {"messageId": "a1", "role": "assistant", "excerpt": "第一答", "content": "第一答"},
    });
    let session = AgentSession {
        title: "图解".into(),
        selected_paths: vec!["a.md".into()],
        messages: vec![
            text_msg("u1", "user", "第一问"),
            text_msg("a1", "assistant", "第一答"),
            user2,
            text_msg("a2", "assistant", "旧的第二答"),
            text_msg("u3", "user", "第三问"),
            text_msg("a3", "assistant", "第三答"),
        ],
        summary: "包含 u2 的旧摘要".into(),
        summary_through: Some("a2".into()),
        completed_message_count: 6,
        context_usage: Some(AgentContextUsage {
            input_tokens: 800,
            ..Default::default()
        }),
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    let req = Uuid::now_v7().to_string();
    let input = AgentRegenerateInput {
        session_id: id.clone(),
        message_id: "a2".into(),
        request_id: req.clone(),
        provider_id: "p1".into(),
        selected_paths: vec!["a.md".into()],
    };
    let (prepared, rebuilt) = files.prepare_regenerate(&input, &["a.md".into()]).unwrap();
    let kinds: Vec<(&str, &str)> = prepared
        .messages
        .iter()
        .map(|m| (m.role.as_str(), m.kind.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("user", "text"),
            ("assistant", "text"),
            ("user", "text"),
            ("assistant", "running"),
        ]
    );
    assert_eq!(prepared.messages[2].id, "u2");
    assert_eq!(prepared.messages[2].data["requestId"], req);
    assert_eq!(prepared.messages[2].data["quote"]["messageId"], "a1");
    assert_eq!(prepared.completed_message_count, 2);
    assert!(prepared.summary.is_empty());
    assert!(prepared.summary_through.is_none());
    assert!(prepared.context_usage.is_none());
    assert_eq!(rebuilt.content, "解释这张图");
    assert_eq!(rebuilt.images.len(), 1);
    assert_eq!(rebuilt.images[0].name, "a.png");
}

#[test]
/// 重新生成同时收窄资料范围时，封住该轮之前历史并清理越权引用，禁止对范围外消息重试。
fn prepare_regenerate_narrowing_seals_prior_history_and_rejects_out_of_scope() {
    let mut user1 = text_msg("u1", "user", "追问");
    user1.data = json!({
        "quote": {"messageId": "a0", "role": "assistant", "excerpt": "旧回复", "content": "旧回复"},
    });
    let session = AgentSession {
        title: "收窄重试".into(),
        selected_paths: vec!["a.md".into(), "b.md".into()],
        messages: vec![
            text_msg("u0", "user", "旧问题"),
            text_msg("a0", "assistant", "旧回复"),
            user1,
            text_msg("a1", "assistant", "待重答"),
        ],
        completed_message_count: 4,
        ..Default::default()
    };
    let (_dir, files, id) = seed_session(session);

    let req = Uuid::now_v7().to_string();
    let input = AgentRegenerateInput {
        session_id: id.clone(),
        message_id: "a1".into(),
        request_id: req,
        provider_id: "p1".into(),
        selected_paths: vec!["b.md".into()],
    };
    let (prepared, _) = files.prepare_regenerate(&input, &["b.md".into()]).unwrap();
    assert_eq!(prepared.scope_through.as_deref(), Some("a0"));
    assert_eq!(prepared.scope_start(), 2);
    assert!(prepared.messages[2].data.get("quote").is_none());

    // 边界之前的消息不允许重新生成。
    let blocked = AgentRegenerateInput {
        session_id: id,
        message_id: "a0".into(),
        request_id: Uuid::now_v7().to_string(),
        provider_id: "p1".into(),
        selected_paths: vec!["b.md".into()],
    };
    assert!(files
        .prepare_regenerate(&blocked, &["b.md".into()])
        .is_err());
}
