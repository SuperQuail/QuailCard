use super::*;
use crate::{
    agent_models::{AgentMessage, AgentSession},
    ai::ToolDefinition,
    models::{CardInput, ReviewRating, SubmitReviewInput, UndoReviewInput},
    services::agent_ports::{AgentFuture, AgentModel, AgentModelReply, AgentRepository},
    storage::{
        agent::study::Base,
        testutil::{self, TempDir},
    },
};
use serde_json::{json, Value};

struct Selection;
impl AgentModel for Selection {
    /// 模型替身拒绝历史、工具和额外选区，验证独立调用的最小载荷。
    fn call<'a>(
        &'a self,
        system: &'a str,
        messages: &'a [Value],
        tools: &'a [ToolDefinition],
        _: &'a (dyn Fn(&str) + Send + Sync),
        _: &'a (dyn Fn(&str) + Send + Sync),
    ) -> AgentFuture<'a, AgentModelReply> {
        assert_eq!(system, service::TRANSLATE);
        assert!(tools.is_empty());
        assert_eq!(messages, &[json!({"role":"user","content":"test"})]);
        Box::pin(async {
            Ok(AgentModelReply {
                text: " 测试 ".into(),
                ..Default::default()
            })
        })
    }
}

#[tokio::test]
/// 翻译不会持有聊天历史或注册工具。
async fn translation_is_stateless() {
    assert_eq!(
        service::request(&Selection, service::TRANSLATE, "test")
            .await
            .unwrap(),
        "测试"
    );
}

/// 构造独立写入，测试不依赖外部模型。
fn update(session: &str, base: Base, body: &str) -> Update {
    Update {
        session: session.into(),
        scope: vec![],
        base,
        added: vec![body.into()],
        body: body.into(),
    }
}

#[test]
/// 取消进行中的请求和已生成的草稿都不创建目录，其他窗口也无法取走内容。
fn cancellation_is_isolated_and_never_writes() {
    let dir = TempDir::new();
    for ready in [false, true] {
        let id = Uuid::now_v7().to_string();
        let (tx, mut rx) = oneshot::channel();
        requests().unwrap().push(Pending {
            id: id.clone(),
            token: Uuid::now_v7(),
            owner: "a".into(),
            root: dir.path().into(),
            created: Instant::now(),
            cancel: tx,
            session: "session".into(),
            provider: "local".into(),
            stage: if ready {
                Stage::Ready(Box::new(Draft {
                    update: update("session", Base::default(), "test"),
                    check: Check::default(),
                }))
            } else {
                Stage::Running
            },
        });
        cancel("b", &id).unwrap();
        assert!(take("b", &id).is_err());
        cancel("a", &id).unwrap();
        assert!(rx.try_recv().is_ok());
        assert!(take("a", &id).is_err());
        cancel("a", &id).unwrap();
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
/// 压缩后仍能按原文整理当前范围，无法定位授权边界时不回退到完整历史。
fn scoped_notes_include_compressed_turns_but_never_revoked_history() {
    let mut session = AgentSession::default();
    for (id, role, content) in [
        ("old", "user", "旧资料"),
        ("boundary", "assistant", "已移除内容"),
        ("question", "user", "讲解本章"),
        ("summary", "assistant", "应保留的术语"),
    ] {
        session.messages.push(AgentMessage {
            id: id.into(),
            role: role.into(),
            content: content.into(),
            kind: "text".into(),
            ..Default::default()
        });
    }
    session.selected_paths = vec!["本章.md".into()];
    session.scope_through = Some("boundary".into());
    session.summary_through = Some("summary".into());
    let extract = |s: &AgentSession| {
        service::Material::collect(s, &Default::default(), &s.selected_paths)
            .records
            .join("\n")
    };
    let text = extract(&session);
    assert!(text.contains("应保留的术语"));
    assert!(!text.contains("已移除内容"));
    session.scope_through = Some("missing".into());
    assert!(!extract(&session).contains("应保留的术语"));
}

#[test]
/// 旧格式仅保存范围通知，直接整理笔记也要隔离历史；显式空列表代表全库。
fn restricted_note_skips_legacy_and_whole_vault_answers() {
    let mut session = AgentSession {
        selected_paths: vec!["本章.md".into()],
        summary: "本轮资料范围已变更，请仅按当前授权重新检索。".into(),
        summary_through: Some("boundary".into()),
        ..Default::default()
    };
    for (id, role, content, data) in [
        ("before", "user", "旧问题", json!({})),
        ("boundary", "assistant", "旧回答", json!({})),
        ("all", "user", "全库问题", json!({"selectedPaths": []})),
        ("hidden", "assistant", "全库回答", json!({})),
        ("scoped", "user", "本章问题", json!({})),
        ("visible", "assistant", "本章回答", json!({})),
    ] {
        session.messages.push(AgentMessage {
            id: id.into(),
            role: role.into(),
            kind: "text".into(),
            content: content.into(),
            data,
        });
    }
    let material =
        service::Material::collect(&session, &Default::default(), &session.selected_paths);
    let prompt = material.records.join("\n");
    assert!(prompt.contains("本章回答"));
    assert!(!prompt.contains("旧回答"));
    assert!(!prompt.contains("全库回答"));
    let all = service::Material::collect(&session, &Default::default(), &[]);
    assert_eq!(all.added.len(), 3);
}

#[test]
/// 工具回放、界面统计及被移出范围的回答不参与生成，重复消息只保留一份。
fn dialogue_scope_dedup_and_markdown() {
    let mut session = AgentSession::default();
    let user = AgentMessage {
        role: "user".into(),
        kind: "text".into(),
        content: "讲解".into(),
        data: json!({"selectedPaths":["A.md"]}),
        ..Default::default()
    };
    let answer = AgentMessage {
        role: "assistant".into(),
        kind: "text".into(),
        content: "定理".into(),
        ..Default::default()
    };
    session.messages = vec![
        user.clone(),
        answer.clone(),
        user,
        answer,
        AgentMessage {
            kind: "exchange".into(),
            content: "secret".into(),
            ..Default::default()
        },
    ];
    let mut m = service::Material::collect(&session, &Default::default(), &[]);
    assert_eq!(m.added.len(), 1);
    assert!(!m.records.join("\n").contains("secret"));
    assert!(
        service::Material::collect(&session, &m.added.iter().cloned().collect(), &[])
            .added
            .is_empty()
    );
    assert!(
        service::Material::collect(&session, &Default::default(), &["B.md".into()])
            .added
            .is_empty()
    );
    session.messages.insert(
        1,
        AgentMessage {
            kind: "note".into(),
            data: json!({"path":"B.md"}),
            ..Default::default()
        },
    );
    session.messages.truncate(3);
    assert!(
        service::Material::collect(&session, &Default::default(), &["A.md".into()])
            .added
            .is_empty()
    );
    assert!(m.render("NO_STUDY", "", "today").is_err());
    let (name, text) = m.render("# ../题目\n[[假链接]]", "", "today").unwrap();
    assert!(!name.contains('/'));
    assert!(!text.contains("[[") && !text.contains("复习结果"));
    m.review(
        "id".into(),
        "A.md".into(),
        "题".into(),
        "解".into(),
        "hard".into(),
    );
    let (_, body) = m.render("# 补充\n知识", "初稿", "today").unwrap();
    assert!(body.starts_with("初稿") && body.contains("[[A.md]]") && body.contains("困难 1 次"));
    assert_eq!(service::date(0, 0), "1970-01-01");
    assert_eq!(service::date(0, -480), "1969-12-31");
    assert_eq!(service::date(16 * 3600, 480), "1970-01-02");
}

#[test]
/// 同名避让、并发首写、撤销回退、手改冲突、删除会话保留笔记都经过真实存储。
fn study_ledger_tracks_undo_and_protects_edits() {
    let dir = TempDir::new();
    let files = AgentFiles::new(dir.path()).unwrap();
    let session = files.create_session().unwrap().id;
    let id = || Uuid::now_v7().to_string();
    assert!(files.study_scope(&["../a.md".into()]).is_err());
    assert!(files.study_scope(&["missing.md".into()]).is_err());
    let path = files.study_path("知识").unwrap();
    assert!(!dir.path().join("学习笔记").exists());
    let first = files
        .commit_study(
            &id(),
            update(
                &session,
                Base {
                    path: path.clone(),
                    ..Default::default()
                },
                "初稿",
            ),
        )
        .unwrap();
    assert_ne!(files.study_path("知识").unwrap(), path);
    let stale = update(
        &session,
        Base {
            path: files.study_path("其他").unwrap(),
            ..Default::default()
        },
        "重复",
    );
    assert!(files.commit_study(&id(), stale).is_err());
    let base = files.study_base(&session).unwrap();
    assert!(base.seen.contains("初稿"));
    let second = files
        .commit_study(&id(), update(&session, base, "初稿\n补充"))
        .unwrap();
    files.undo(&second.id, false).unwrap();
    let base = files.study_base(&session).unwrap();
    assert_eq!(base.revision, first.id);
    assert_eq!(base.seen.len(), 1);
    assert_eq!(files.study_original(&base).unwrap(), "初稿");
    files
        .change(&id(), &path, "手改", base.hash.as_deref())
        .unwrap();
    assert!(files.study_original(&base).is_err());
    assert!(files
        .commit_study(&id(), update(&session, base, "覆盖"))
        .is_err());
    files.delete_session(&session).unwrap();
    assert_eq!(files.read(&path).unwrap()["content"], "手改");
}

#[tokio::test]
/// 验证真实幂等键、资料范围和撤回，伪造的界面总数不能成为学习事实。
async fn only_committed_in_scope_reviews_count() {
    let (storage, _config, dir) = testutil::test_storage().await;
    let mut session = AgentSession::default();
    session.messages.push(AgentMessage {
        id: "message".into(),
        kind: "review".into(),
        data: json!({"paths":[],"progress":{"stats":{"good":999}}}),
        ..Default::default()
    });
    let read = |scope: &[String]| storage.study_reviews(dir.path(), &session, scope).unwrap();
    assert!(read(&[]).is_empty());
    let card = storage
        .save_card(CardInput {
            id: None,
            note_path: "a.md".into(),
            source_ref: None,
            source: None,
            kind: "qa".into(),
            front: "问题".into(),
            back: "答案".into(),
            detail: None,
            example: None,
            aliases: vec![],
            rubric: vec![],
        })
        .await
        .unwrap();
    let key = format!("message:0:{}:0", card.id);
    storage
        .submit_review(SubmitReviewInput {
            card_id: card.id.clone(),
            rating: ReviewRating::Hard,
            expected_version: 0,
            idempotency_key: key.clone(),
        })
        .await
        .unwrap();
    assert!(read(&["b.md".into()]).is_empty());
    assert_eq!(read(&[]).len(), 1);
    assert_eq!(read(&[])[0].rating, "hard");
    storage
        .undo_last_review(UndoReviewInput {
            card_id: card.id,
            idempotency_key: key,
        })
        .await
        .unwrap();
    assert!(read(&[]).is_empty());
}
