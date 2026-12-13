//! 独立临时库验证学习笔记任务边界，无网络、外部模型和真实笔记依赖。
use super::*;
use crate::{
    agent_models::{AgentMessage, AgentSession},
    services::agent_ports::AgentRepository,
    storage::testutil::{self, TempDir},
};
use serde_json::json;

/// 模拟保存一轮完整问答，不经过聊天模型。
fn append(session: &mut AgentSession, text: &str) {
    for (role, content) in [("user", "请解释"), ("assistant", text)] {
        session.messages.push(AgentMessage {
            id: Uuid::now_v7().to_string(),
            role: role.into(),
            kind: "text".into(),
            content: content.into(),
            ..Default::default()
        });
    }
    session.completed_message_count = session.messages.len();
}

#[tokio::test]
/// 100% 上下文和六位数字的原文不影响收集；并行追加的问答留在下一次，撤销后恢复。
async fn long_snapshot_survives_chat_growth_and_undo() {
    let (storage, _config, dir) = testutil::test_storage().await;
    let files = AgentFiles::new(dir.path()).unwrap();
    let mut session = files.create_session().unwrap();
    session.context_usage = Some(crate::agent_models::AgentContextUsage {
        input_tokens: 4096,
        context_window: Some(4096),
        ..Default::default()
    });
    append(
        &mut session,
        &format!("{}第一轮结尾", "甲乙".repeat(60_000)),
    );
    files.save_session(&session).unwrap();
    let collect = || {
        Snapshot::collect(
            &storage,
            dir.path(),
            &session.id,
            &[],
            "2026-12-13".into(),
            false,
        )
        .unwrap()
    };
    let work = collect();
    assert_eq!(work.material.dialogues, 1);
    assert!(work.material.records[0].contains("第一轮结尾"));
    let mut next = session.clone();
    append(&mut next, "新的一轮");
    files.save_session(&next).unwrap();
    work.check
        .verify(&storage, dir.path(), &session.id, &[], &work.base)
        .unwrap();
    let update = work
        .draft(dir.path(), "# 主题\n## 知识点\n第一轮整理")
        .unwrap();
    let saved = files
        .commit_study(&Uuid::now_v7().to_string(), update)
        .unwrap();
    let remaining = collect();
    assert_eq!(remaining.material.dialogues, 1);
    assert!(remaining.material.records[0].contains("新的一轮"));
    assert!(!remaining.material.records[0].contains("第一轮结尾"));
    let more = remaining
        .draft(dir.path(), "# 新主题\n## 知识点\n第二轮补充")
        .unwrap();
    assert_eq!(more.base.path, saved.path);
    assert_eq!(more.body.matches("## 知识点").count(), 1);
    assert!(more.body.contains("第一轮整理") && more.body.contains("第二轮补充"));
    let second = files
        .commit_study(&Uuid::now_v7().to_string(), more)
        .unwrap();
    assert!(collect().material.added.is_empty());
    files.undo(&second.id, false).unwrap();
    assert_eq!(collect().material.dialogues, 1);
    files.save_session(&session).unwrap();
    assert!(remaining
        .check
        .verify(&storage, dir.path(), &session.id, &[], &remaining.base)
        .is_err());
}

#[test]
/// 运行中的请求不能因十分钟超时而被清理，空闲草稿仍自动回收。
fn running_job_outlives_idle_expiry() {
    let dir = TempDir::new();
    let id = Uuid::now_v7().to_string();
    let start = Start {
        owner: "test",
        session: "long-running",
        provider: "local",
        paths: vec![],
        request_id: None,
        tz_offset_minutes: 0,
        recreate: false,
    };
    let run = register(&start, &id, dir.path()).unwrap();
    let age = || {
        let mut queue = requests().unwrap();
        queue.iter_mut().find(|p| p.id == id).unwrap().created -= Duration::from_secs(610);
    };
    age();
    assert!(requests().unwrap().iter().any(|p| p.id == id));
    assert!(register(&start, &Uuid::now_v7().to_string(), dir.path()).is_err());
    run.lease
        .park(Stage::Ready(Box::new(Draft {
            check: Check::default(),
            update: Update {
                session: start.session.into(),
                scope: vec![],
                base: Default::default(),
                added: vec![],
                body: "临时草稿".into(),
            },
        })))
        .unwrap();
    age();
    assert!(!requests().unwrap().iter().any(|p| p.id == id));
}

#[test]
/// 已重试的快照只交给原窗口；重试期间取消后不能被上一代结果重新登记。
fn retry_identity_is_private_and_single_use() {
    let dir = TempDir::new();
    let id = Uuid::now_v7().to_string();
    let mut input = Start {
        owner: "one",
        session: "retry",
        provider: "local",
        paths: vec![],
        request_id: None,
        tz_offset_minutes: 0,
        recreate: false,
    };
    let original = register(&input, &id, dir.path()).unwrap();
    let mut material = service::Material::default();
    material.records.push("原始材料".into());
    let snapshot = Snapshot {
        session: input.session.into(),
        scope: vec![],
        material,
        base: Default::default(),
        original: String::new(),
        edited: false,
        date: "2026-12-13".into(),
        check: Check::default(),
        cache: Default::default(),
        model: None,
    };
    original
        .lease
        .park(Stage::Retry(Box::new(snapshot)))
        .unwrap();
    input.owner = "two";
    assert!(register(&input, &id, dir.path()).is_err());
    input.owner = "one";
    let mut resumed = register(&input, &id, dir.path()).unwrap();
    assert_eq!(
        resumed.resume.as_ref().unwrap().material.records,
        ["原始材料"]
    );
    cancel(input.owner, &id).unwrap();
    assert!(resumed.stop.try_recv().is_ok());
    assert!(resumed
        .lease
        .park(Stage::Retry(resumed.resume.take().unwrap()))
        .is_err());
}

#[test]
/// 只有唯一匹配的真实收据可作依据，不能从未授权路径、回放、内部推理和未完成轮次补材料。
fn evidence_is_whitelisted_and_authorized() {
    let mut s = AgentSession::default();
    append(&mut s, "Java 引用相等");
    s.messages[0].data = json!({"selectedPaths":["A.md"]});
    let receipt = json!({"ok":true,"result":{"path":"A.md","lines":[{"text":"Java 引用相等"},{"text":"无关的另一行"}]}});
    s.messages.insert(1, AgentMessage { kind:"exchange".into(), data:json!({"calls":[{"id":"x","name":"read_note"}],"results":[{"tool_call_id":"x","content":receipt.to_string()}],"replay":"不应发送"}), ..Default::default() });
    s.completed_message_count = 3;
    s.messages.push(AgentMessage {
        role: "assistant".into(),
        kind: "text".into(),
        content: "尚未提交".into(),
        ..Default::default()
    });
    let collect = |session: &AgentSession| {
        service::Material::collect(session, &Default::default(), &["A.md".into()])
    };
    let m = collect(&s);
    assert_eq!(m.dialogues, 1);
    assert!(m.sources.contains("A.md") && m.records[0].contains("excerpts"));
    for text in ["无关的另一行", "不应发送", "尚未提交"] {
        assert!(!m.records[0].contains(text));
    }
    s.messages[1].data["results"][0]["content"] =
        json!(receipt.to_string().replace("A.md", "B.md"));
    assert!(collect(&s).records.is_empty());
}

#[test]
/// 脱敏展示保留未命中字段和原始换行；普通重复段落不会破坏围栏内的伪标题。
fn safe_preview_and_markdown_sections() {
    let text = json!([{"dialogue":["术语", "第一行\n密码=敏感示例\n下一行"]}]).to_string();
    let shown = display_input(&text);
    assert!(!shown.contains("敏感示例"));
    assert!(shown.contains("下一行") && shown.contains("术语"));
    let old = "# 主题\n\n## 甲\n\n```text\n## 不是标题\n```\n\n## 乙\n\n定义\n";
    let new = "# 主题\n\n## 甲\n\n补充\n\n## 乙\n\n定义\n";
    let body = service::merge_generated(old, new, "2026-12-13");
    assert!(body.contains("```text\n## 不是标题\n```\n\n补充"));
    assert_eq!(body.matches("定义").count(), 1);
}
