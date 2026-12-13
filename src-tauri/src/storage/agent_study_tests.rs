use super::*;
use crate::{
    agent_models::AgentMessage, services::agent_ports::AgentRepository, storage::testutil::TempDir,
};
use serde_json::json;
use uuid::Uuid;

/// 用独立操作身份模拟主线程提交，避免触发外部模型或实际知识库。
fn save(
    files: &AgentFiles,
    session: &str,
    base: Base,
    body: &str,
) -> Result<AgentChange, CommandError> {
    files.commit_study(
        &Uuid::now_v7().to_string(),
        Update {
            session: session.into(),
            scope: vec![],
            base,
            added: vec![body.into()],
            body: body.into(),
        },
    )
}

/// 每个测试独占临时目录，首次写入也经过真实日志和关联流程。
fn setup(dir: &TempDir) -> (AgentFiles, String, AgentChange) {
    let files = AgentFiles::new(dir.path()).unwrap();
    let session = files.create_session().unwrap().id;
    let first = save(
        &files,
        &session,
        Base {
            path: files.study_path("原稿").unwrap(),
            ..Default::default()
        },
        "原稿",
    )
    .unwrap();
    (files, session, first)
}

#[test]
/// 即使重新打开也只能在用户正文后追加；生成期间再次编辑必须撤回草稿。
fn edited_body_survives_two_appends_and_undo() {
    let dir = TempDir::new();
    let (files, session, first) = setup(&dir);
    let path = dir.path().join(&first.path);
    std::fs::write(&path, "手改").unwrap();
    let (base, text, edited) = files.study_snapshot(&session, true).unwrap();
    assert!(edited && !base.recreate);
    assert_eq!(text, "手改");
    assert_eq!(base.hash, Some(changes::hash(&text)));
    assert!(save(&files, &session, base.clone(), "覆盖").is_err());
    std::fs::write(&path, "再次编辑").unwrap();
    assert!(save(&files, &session, base, "手改\n过期").is_err());
    let (base, _, _) = files.study_snapshot(&session, false).unwrap();
    let second = save(&files, &session, base, "再次编辑\n甲").unwrap();
    let reopened = AgentFiles::new(dir.path()).unwrap();
    let (base, text, edited) = reopened.study_snapshot(&session, false).unwrap();
    assert!(edited);
    assert_eq!(text, second.after);
    let third = save(&reopened, &session, base, "再次编辑\n甲\n乙").unwrap();
    assert!(reopened.study_snapshot(&session, false).unwrap().2);
    reopened.undo(&third.id, false).unwrap();
    assert!(reopened.study_snapshot(&session, false).unwrap().2);
    reopened.undo(&second.id, false).unwrap();
    let (_, text, edited) = reopened.study_snapshot(&session, false).unwrap();
    assert!(edited);
    assert_eq!(text, "再次编辑");
}

#[test]
/// 删除确认只作用于本次快照，恢复原件或抢先重建会让旧草稿失效；撤销恢复上一段历史。
fn recreate_rechecks_original_and_resets_seen_until_undo() {
    let dir = TempDir::new();
    let (files, session, first) = setup(&dir);
    let path = dir.path().join(&first.path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        files.study_base(&session).err().unwrap().code,
        "AGENT_STUDY_MISSING"
    );
    assert_eq!(
        files.study_snapshot(&session, false).err().unwrap().code,
        "AGENT_STUDY_MISSING"
    );
    let (mut base, text, edited) = files.study_snapshot(&session, true).unwrap();
    assert!(base.path.is_empty() && base.hash.is_none() && base.seen.is_empty());
    assert_eq!(base.revision, first.id);
    assert!(text.is_empty() && !edited);
    base.path = files.study_path("重建").unwrap();
    std::fs::write(&path, "原稿").unwrap();
    assert!(save(&files, &session, base.clone(), "重建").is_err());
    std::fs::remove_file(&path).unwrap();
    let change = save(&files, &session, base.clone(), "重建").unwrap();
    base.path = files.study_path("并发").unwrap();
    assert!(save(&files, &session, base, "重复").is_err());
    let current = files.study_base(&session).unwrap();
    assert!(current.seen.contains("重建") && !current.seen.contains("原稿"));
    let appended = save(&files, &session, current, "重建\n追加").unwrap();
    assert!(!files.study_base(&session).unwrap().seen.contains("原稿"));
    files.undo(&appended.id, false).unwrap();
    files.undo(&change.id, false).unwrap();
    std::fs::write(&path, "原稿").unwrap();
    let restored = files.study_base(&session).unwrap();
    assert_eq!(restored.revision, first.id);
    assert!(restored.seen.contains("原稿") && !restored.seen.contains("重建"));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        files.study_snapshot(&session, true).err().unwrap().code,
        "AGENT_NOTE_CONFLICT"
    );
}

#[test]
/// 指纹覆盖截断点之后的变化，新增复习不改变原有记录的指纹。
fn fingerprints_cover_complete_review() {
    let mut review = Review {
        key: "key".into(),
        path: "甲.md".into(),
        question: "题".repeat(1300),
        answer: "答".repeat(1300),
        rating: "hard".into(),
    };
    let mut keys = BTreeSet::from([review_fingerprint(&review)]);
    review.answer.push('变');
    assert!(keys.insert(review_fingerprint(&review)));
    review.question.push('变');
    assert!(keys.insert(review_fingerprint(&review)));
    review.rating = "good".into();
    assert!(keys.insert(review_fingerprint(&review)));
    review.path = "乙.md".into();
    assert!(keys.insert(review_fingerprint(&review)));
    review.key = "other".into();
    assert!(keys.insert(review_fingerprint(&review)));
}

#[test]
/// 超过普通工具的读取上限后仍能继续整理，并按完整正文撤销。
fn large_study_roundtrip() {
    let dir = TempDir::new();
    let (files, session, _) = setup(&dir);
    let body = "字".repeat(100_000);
    let change = save(&files, &session, files.study_base(&session).unwrap(), &body).unwrap();
    let (base, original, edited) = files.study_snapshot(&session, false).unwrap();
    assert_eq!(original, body);
    assert!(!edited);
    assert_eq!(files.study_original(&base).unwrap(), body);
    files.undo(&change.id, false).unwrap();
    assert_eq!(files.study_snapshot(&session, false).unwrap().1, "原稿");
}

#[test]
/// 只有当前会话且范围完整的知识可导出；证据、管理字段和已删内容不参与生成。
fn observations_respect_scope_deletion_and_settings() {
    let dir = TempDir::new();
    let files = AgentFiles::new(dir.path()).unwrap();
    let mut s = files.create_session().unwrap();
    s.selected_paths = vec!["甲.md".into(), "乙.md".into()];
    for path in &s.selected_paths {
        std::fs::write(dir.path().join(path), "资料").unwrap();
    }
    s.messages = vec![
        AgentMessage {
            id: "u".into(),
            role: "user".into(),
            kind: "text".into(),
            content: "讲解时态".into(),
            data: json!({"requestId":"req"}),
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
    files.record_progress(&s.id, "req", &json!({"subject":"英语","topic":"时态","difficulties":["混淆"],"evidence":["私人原话"]})).unwrap();
    files
        .record_learning_word(
            serde_json::from_value(
                json!({"word":"learn","sessionId":s.id,"messageId":"u","sourcePath":"甲.md"}),
            )
            .unwrap(),
        )
        .unwrap();
    let read = |scope: &[String]| files.study_observations(&s.id, scope).unwrap();
    let rows = read(&s.selected_paths);
    assert_eq!(rows, read(&[]));
    assert_eq!(rows.len(), 2);
    let observation = &rows.iter().find(|r| !r.2).unwrap().1;
    assert!(observation.contains("混淆"));
    assert!(
        !observation.contains("私人原话")
            && !observation.contains("甲.md")
            && !observation.contains(&s.id)
    );
    let words = read(&s.selected_paths[..1]);
    assert_eq!(words.len(), 1);
    assert!(words[0].2);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&words[0].1).unwrap(),
        json!({"word":"learn"})
    );
    assert!(files
        .study_observations(&files.create_session().unwrap().id, &[])
        .unwrap()
        .is_empty());
    files.save_learning_settings(true, false).unwrap();
    assert!(read(&s.selected_paths[..1]).is_empty());
    files.save_learning_settings(false, true).unwrap();
    assert!(read(&[]).is_empty());
    files.save_learning_settings(true, true).unwrap();
    let state = serde_json::to_value(files.learning_state(&[]).unwrap()).unwrap();
    for row in state["records"].as_array().unwrap() {
        files
            .delete_learning_record(row["id"].as_str().unwrap())
            .unwrap();
    }
    assert!(read(&[]).is_empty());
}
