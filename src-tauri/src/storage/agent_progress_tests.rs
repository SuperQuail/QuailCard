use super::*;
use crate::{
    agent_models::AgentMessage,
    services::agent_ports::AgentRepository,
    storage::{
        card_files::persist_cards,
        card_records::{CardRecord, HistoryRecord},
        testutil::TempDir,
    },
};

/// 使用真实会话持久化链路，不依赖模型调用。
fn lesson(files: &AgentFiles) -> AgentSession {
    let mut s = files.create_session().unwrap();
    s.selected_paths = vec!["英语.md".into()];
    s.messages = vec![
        AgentMessage {
            id: "u".into(),
            role: "user".into(),
            kind: "text".into(),
            content: "讲解时态".into(),
            data: json!({"requestId":"req"}),
        },
        AgentMessage {
            id: "r".into(),
            kind: "reasoning".into(),
            content: "保密推理".into(),
            ..Default::default()
        },
        AgentMessage {
            id: "a".into(),
            role: "assistant".into(),
            kind: "text".into(),
            content: "时态\n练习完成时".into(),
            ..Default::default()
        },
    ];
    files.save_session(&s).unwrap();
    s
}

#[test]
/// 无手动总结也能跨会话接续，且范围、来源和人工修订均不会被重试覆盖。
fn learning_observations_are_scoped_and_replay_safe() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let session = lesson(&files);
    let reopened = AgentFiles::new(root.path()).unwrap();
    let state = reopened.learning_state(&[]).unwrap();
    assert_eq!(state.records.len(), 1);
    assert!(state.summary.contains("时态"));
    assert!(!state.summary.contains("保密推理"));
    let args =
        json!({"subject":"英语","topic":"时态","difficulties":["混淆"],"nextSteps":["练习"]});
    assert!(files.record_progress(&session.id, "fake", &args).is_err());
    for _ in 0..2 {
        files.record_progress(&session.id, "req", &args).unwrap();
    }
    let mut rows = reopened
        .learning_state(&session.selected_paths)
        .unwrap()
        .records;
    assert_eq!(rows.len(), 1);
    let mut row = rows.pop().unwrap();
    assert_eq!(row.status, "needsPractice");
    assert_eq!(row.source_message_ids, ["u", "a"]);
    assert!(files
        .learning_state(&["其他.md".into()])
        .unwrap()
        .records
        .is_empty());
    assert!(files.learning_state(&["../英语.md".into()]).is_err());
    let other = TempDir::new();
    assert!(AgentFiles::new(other.path())
        .unwrap()
        .learning_state(&[])
        .unwrap()
        .records
        .is_empty());
    row.corrections = vec!["已纠正".into()];
    row.related_notes.clear();
    row.difficulties.clear();
    row.status = "learning".into();
    files.update_learning_record(row.clone()).unwrap();
    assert_eq!(
        files.learning_state(&[]).unwrap().records[0].status,
        "learning"
    );
    std::fs::write(root.path().join("讲义.md"), "独立笔记").unwrap();
    files.link_learning_note(&session.id, "讲义.md").unwrap();
    assert_eq!(
        files.learning_state(&[]).unwrap().records[0]
            .generated_note
            .as_deref(),
        Some("讲义.md")
    );
    assert!(files
        .learning_state(&session.selected_paths)
        .unwrap()
        .records[0]
        .generated_note
        .is_none());
    assert!(files.record_progress(&session.id, "req", &args).is_err());
    std::fs::write(root.path().join("英语.md"), "时态练习").unwrap();
    assert!(files
        .study_observations(&session.id, &session.selected_paths)
        .unwrap()
        .iter()
        .any(|(_, text, _)| text.contains("已纠正")));
    files.delete_learning_record(&row.id).unwrap();
    files.save_session(&session).unwrap();
    assert!(files.learning_state(&[]).unwrap().records.is_empty());
}

#[test]
/// 快照伪造分数不会影响统计；改档、撤销、删除均立即反映，卡片文件不被写回。
fn learning_reviews_follow_history_not_snapshot() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut session = files.create_session().unwrap();
    session.messages.push(AgentMessage {
        id: "m".into(),
        kind: "review".into(),
        data: json!({}),
        ..Default::default()
    });
    files.save_session(&session).unwrap();
    files.save_review(&session.id,"m",json!({"queue":[{"id":"c","notePath":"A.md"},{"id":"d","notePath":"A.md"}],"stats":{"good":99},"historyStack":[{"cardId":"c","idempotencyKey":"m:0:c:1"}],"outcomes":[{"answer":"我的答案"}]})).unwrap();
    let write = |result: &str| {
        let mut card = CardRecord {
            id: "c".into(),
            front: "原题".into(),
            ..Default::default()
        };
        if !result.is_empty() {
            card.history.push(HistoryRecord {
                result: result.into(),
                idempotency_key: "m:0:c:1".into(),
                reviewed_at: now_timestamp(),
                ai_evaluation: Some(json!({"feedback":"真实反馈"})),
                ..Default::default()
            });
        }
        persist_cards(root.path(), "A.md", &[card]).unwrap();
    };
    let read = || files.learning_state(&[]).unwrap().records.pop().unwrap();
    write("again");
    let row = read();
    assert_eq!(row.session_id, session.id);
    assert_eq!(row.status, "needsPractice");
    assert!(row.evidence[0].contains("我的答案"));
    assert!(row.evidence[0].contains("真实反馈"));
    assert_eq!(row.review_results.unwrap().forgot, 1);
    write("good");
    let stats = read().review_results.unwrap();
    assert_eq!((stats.total, stats.remembered, stats.remaining), (1, 1, 1));
    write("");
    let stats = read().review_results.unwrap();
    assert_eq!((stats.total, stats.remaining), (0, 2));
    write("hard");
    let bytes = std::fs::read(root.path().join(".quailcard/A.json")).unwrap();
    files.delete_learning_record(&read().id).unwrap();
    assert!(files.learning_state(&[]).unwrap().records.is_empty());
    assert_eq!(
        bytes,
        std::fs::read(root.path().join(".quailcard/A.json")).unwrap()
    );
}

#[test]
/// 开关、分页、损坏缓存与偏好隔离。
fn learning_settings_cache_and_paging() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    files.save_memory("偏好").unwrap();
    files.save_learning_settings(true, false).unwrap();
    files.learning_words(&[], None, &["skip"]).unwrap();
    files.save_learning_settings(true, true).unwrap();
    files
        .learning_words(&[], None, &["alpha", "beta", "alpha"])
        .unwrap();
    assert_eq!(files.learning_state(&[]).unwrap().records.len(), 2);
    let page = files
        .query_progress(&[], &json!({"limit":1,"include":["covered"]}))
        .unwrap();
    assert_eq!(page["nextOffset"], 1);
    assert!(page["results"][0].get("evidence").is_none());
    assert!(files.query_progress(&[], &json!({"limit":99})).is_err());
    let cache = files.vault.safe_path(CACHE).unwrap();
    std::fs::write(&cache, "broken").unwrap();
    assert!(!files.learning_state(&[]).unwrap().summary.is_empty());
    assert!(cache.exists());
    files.clear_learning_cache().unwrap();
    assert!(!cache.exists());
    files.save_learning_settings(false, true).unwrap();
    files.learning_words(&[], None, &["gamma"]).unwrap();
    assert!(files.learning_context(&[], "").unwrap().is_none());
    assert!(files.query_progress(&[], &json!({})).is_err());
    assert_eq!(files.learning_state(&[]).unwrap().records.len(), 2);
    assert_eq!(files.memory().unwrap().content, "偏好");
}
