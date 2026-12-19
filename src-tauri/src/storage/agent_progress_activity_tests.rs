//! 只用临时库和合成课堂，通过实际 begin、save_session、record_progress 和重开读取验证。
use super::*;
use crate::{
    agent_models::{AgentInput, AgentMessage},
    services::{agent::begin, agent_ports::AgentRepository},
    storage::testutil::TempDir,
};

/// 模拟真实请求先落盘，助手尚未回复就可调用工具。
fn ask(files: &AgentFiles, s: &mut AgentSession, req: &str, text: &str) -> String {
    let input = AgentInput {
        session_id: s.id.clone(),
        request_id: req.into(),
        content: text.into(),
        provider_id: "test".into(),
        selected_paths: s.selected_paths.clone(),
        images: vec![],
        quote_message_id: None,
    };
    begin(files, s, &input).unwrap();
    s.messages.pop();
    s.messages.last().unwrap().id.clone()
}

/// 私有块紧邻公开回复，验证来源只指向公开文本。
fn reply(files: &AgentFiles, s: &mut AgentSession, id: &str, text: &str) {
    for (kind, content) in [
        ("reasoning", "私有推理"),
        ("exchange", "工具原文"),
        ("text", text),
    ] {
        s.messages.push(AgentMessage {
            id: format!("{kind}-{id}"),
            role: "assistant".into(),
            kind: kind.into(),
            content: content.into(),
            data: Value::Null,
        });
    }
    files.save_session(s).unwrap();
}

/// 模型只给概括，不回显题干或用户聊天。
fn observation() -> Value {
    json!({"subject":"合成课程","topic":"规则辨析","evidence":["尝试作答"]})
}

#[test]
/// 十轮不依赖关键词窗口，重试不得重复计数，助手回复应补全当前来源。
fn continuous_quiz_reopens_with_local_evidence() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    let anchor = ask(&files, &mut s, "start", "考我十道题，每次一题");
    reply(&files, &mut s, "0", "第一题，选 A 还是 B？");
    for (i, text) in [
        "B",
        "不会",
        "想不起来",
        "两种符号相邻才算一组",
        "我改选 A",
        "A",
        "B",
        "A",
        "B",
        "A",
    ]
    .iter()
    .enumerate()
    {
        let req = format!("r{i}");
        let user = ask(&files, &mut s, &req, text);
        let mut args = observation();
        if i == 4 {
            args["corrections"] = json!(["修正选项"]);
        }
        for _ in 0..2 {
            files.record_progress(&s.id, &req, &args).unwrap();
        }
        let question = format!("text-{i}");
        let next = (i + 1).to_string();
        reply(
            &files,
            &mut s,
            &next,
            if i == 2 {
                "请用自己的话复述规则。"
            } else {
                "纠正后，下一题选哪项？"
            },
        );
        let rows = AgentFiles::new(root.path())
            .unwrap()
            .learning_state(&[])
            .unwrap()
            .records;
        let observations = rows
            .iter()
            .filter(|r| r.kind == "observation")
            .collect::<Vec<_>>();
        assert_eq!(observations.len(), i + 1);
        let row = observations
            .iter()
            .find(|r| r.source_message_ids.last() == Some(&format!("text-{next}")))
            .unwrap();
        assert_eq!(row.source_message_ids.first(), Some(&anchor));
        assert!(row.source_message_ids.contains(&question));
        assert!(row.source_message_ids.contains(&user));
        assert!(row.source_message_ids.len() <= 5);
        assert_eq!(row.evidence.len(), 1);
        assert!(row.related_notes.is_empty() && row.review_results.is_none());
        assert_eq!(row.status, "unverified");
        assert!(!json!(row).to_string().contains("私有推理"));
        assert!(!row
            .source_message_ids
            .iter()
            .any(|id| id.starts_with("exchange-") || id.starts_with("reasoning-")));
    }
}

#[test]
/// 模拟无笔记的连续列举和提示，提交时助手尚未说出工具里概括的主题。
fn recall_after_hint_without_topic_or_note() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    let start = ask(&files, &mut s, "r1", "带我背诵 Java 语言的特点");
    reply(&files, &mut s, "r1", "Java 语言有哪些特点？");
    let answer = ask(&files, &mut s, "r2", "简单性、安全性、跨平台性");
    reply(&files, &mut s, "r2", "还差一项，想想和网络有关的。");
    let last = ask(&files, &mut s, "r3", "想不起来了。");
    let args = json!({"subject":"计算机基础", "topic":"编程语言的特点", "difficulties":["未能回忆起支持网络编程"],"covered":[],"evidence":[],"corrections":[],"nextSteps":["无提示复述"]});
    files.record_progress(&s.id, "r3", &args).unwrap();
    let state = files.learning_state(&[]).unwrap();
    let row = state
        .records
        .iter()
        .find(|r| r.kind == "observation")
        .unwrap();
    assert_eq!(
        row.source_message_ids,
        [start, answer, "text-r2".to_string(), last]
    );
    assert_eq!(row.status, "needsPractice");
    let summary=files.query_progress(&[],&json!({"subject":"计算机基础","topic":"网络编程","days":null,"include":["difficulties"],"limit":10,"offset":0})).unwrap();
    assert_eq!(summary["results"][0]["topic"], "编程语言的特点");
}

#[test]
/// 可见题干和实际作答可共同开启活动，普通反问、孤立字母和旧题不能建立记录。
fn structured_question_establishes_context_only_with_answer() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    ask(&files, &mut s, "1", "从这里继续吧");
    reply(&files, &mut s, "1", "今天想做什么？");
    ask(&files, &mut s, "2", "B");
    assert_eq!(
        files
            .record_progress(&s.id, "2", &observation())
            .unwrap_err()
            .code,
        "LEARNING_SOURCE_MISSING"
    );
    let start = ask(&files, &mut s, "3", "照刚才的顺序来吧");
    reply(
        &files,
        &mut s,
        "3",
        "第 1 题，以下哪一项是集合接口？\nA. String\nB. List",
    );
    assert_eq!(
        files
            .record_progress(&s.id, "3", &observation())
            .unwrap_err()
            .code,
        "LEARNING_SOURCE_MISSING"
    );
    let answer = ask(&files, &mut s, "4", "B");
    files.record_progress(&s.id, "4", &observation()).unwrap();
    let records = files.learning_state(&[]).unwrap().records;
    assert_eq!(
        records[0].source_message_ids,
        [start, "text-3".to_string(), answer]
    );
    reply(&files, &mut s, "4", "正确，接下来请用自己的话复述。");
    ask(&files, &mut s, "5", "换科，不要再记录了");
    assert!(files.record_progress(&s.id, "5", &observation()).is_err());
}

#[test]
/// 停止、切换和闲聊会清空活动，后续孤立短答不能越界。
fn boundaries_do_not_reopen_old_question() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    for boundary in [
        "停止练习",
        "换题",
        "换科",
        "换个话题",
        "今天天气如何",
        "谢谢",
        "换资料",
    ] {
        let mut s = files.create_session().unwrap();
        s.selected_paths = vec!["合成.md".into()];
        ask(&files, &mut s, "a", "考我");
        reply(&files, &mut s, "a", "请选择 A 或 B？");
        ask(&files, &mut s, "b", boundary);
        assert_eq!(
            files
                .record_progress(&s.id, "b", &observation())
                .unwrap_err()
                .code,
            "LEARNING_SOURCE_MISSING"
        );
        reply(&files, &mut s, "b", "好的。");
        ask(&files, &mut s, "c", "B");
        assert_eq!(
            files
                .record_progress(&s.id, "c", &observation())
                .unwrap_err()
                .code,
            "LEARNING_SOURCE_MISSING"
        );
    }
}

#[test]
/// 真实切换、错误请求、子会话及仅主题命中均不可借用上次作答。
fn observations_check_scope_request_and_root() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    s.selected_paths = vec!["合成.md".into()];
    ask(&files, &mut s, "a", "规则辨析");
    reply(&files, &mut s, "a", "规则辨析");
    assert_eq!(
        files
            .record_progress(&s.id, "a", &observation())
            .unwrap_err()
            .code,
        "LEARNING_SOURCE_MISSING"
    );
    ask(&files, &mut s, "b", "讲解符号");
    files.record_progress(&s.id, "b", &observation()).unwrap();
    reply(&files, &mut s, "b", "请复述规则。");
    s.selected_paths.clear();
    ask(&files, &mut s, "c", "不会");
    assert_eq!(
        files
            .record_progress(&s.id, "b", &observation())
            .unwrap_err()
            .code,
        "LEARNING_REQUEST_MISMATCH"
    );
    assert_eq!(
        files
            .record_progress(&s.id, "c", &observation())
            .unwrap_err()
            .code,
        "LEARNING_SOURCE_MISSING"
    );
    let fresh = ask(&files, &mut s, "d", "换科，讲解数字");
    files.record_progress(&s.id, "d", &observation()).unwrap();
    assert!(files
        .learning_state(&[])
        .unwrap()
        .records
        .iter()
        .any(|r| r.source_message_ids == [fresh.clone()]));
    s.parent_session_id = Some("parent".into());
    files.save_session(&s).unwrap();
    assert_eq!(
        files
            .record_progress(&s.id, "d", &observation())
            .unwrap_err()
            .code,
        "LEARNING_REQUEST_MISMATCH"
    );
}

#[test]
/// 同一轮可观察两个主题。重试只合并同一主题，超过上限不能报告成功或写入一部分。
fn observations_do_not_merge_unrelated_topics() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    ask(&files, &mut s, "r", "讲解两个知识点");
    let save = |topic: &str, items: Vec<String>| {
        files.record_progress(
            &s.id,
            "r",
            &json!({"subject":"Java","topic":topic,"evidence":items}),
        )
    };
    save("集合", vec!["接口".into()]).unwrap();
    save("线程", vec!["调度".into()]).unwrap();
    save(" 集合 ", vec![" 接口 ".into(), "泛型".into()]).unwrap();
    let err = save("集合", (0..16).map(|i| i.to_string()).collect()).unwrap_err();
    assert_eq!(err.code, "LEARNING_INVALID_FIELD");
    assert!(err.message.contains("evidence"));
    reply(&files, &mut s, "r", "讲解结束。");
    let rows = AgentFiles::new(root.path())
        .unwrap()
        .learning_state(&[])
        .unwrap()
        .records;
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .all(|r| r.source_message_ids.last().unwrap() == "text-r"));
    assert_eq!(
        rows.iter().find(|r| r.topic == "集合").unwrap().evidence,
        ["接口", "泛型"]
    );
    assert_eq!(
        rows.iter().find(|r| r.topic == "线程").unwrap().evidence,
        ["调度"]
    );
}

#[test]
/// 直接调用仓储也要拒绝伪造字段，不得用改名绕过人工删除。
fn storage_rejects_spoofed_records_and_respects_tombstones() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut s = files.create_session().unwrap();
    ask(&files, &mut s, "a", "教我辨认形状");
    let save = |args: &Value| files.record_progress(&s.id, "a", args);
    for field in [
        "sourceMessageIds",
        "sessionId",
        "relatedNotes",
        "status",
        "reviewResults",
        "秘密字段",
    ] {
        let mut args = observation();
        args[field] = json!("秘密值");
        let error = save(&args).unwrap_err();
        assert_eq!(error.code, "LEARNING_INVALID_FIELD");
        assert!(!error.message.contains("秘密"));
    }
    save(&observation()).unwrap();
    let row = files.learning_state(&[]).unwrap().records.pop().unwrap();
    files.delete_learning_record(&row.id).unwrap();
    let mut args = observation();
    args["topic"] = json!("换个名称");
    assert_eq!(save(&args).unwrap_err().code, "LEARNING_RECORD_PROTECTED");
    files.save_learning_settings(false, true).unwrap();
    assert_eq!(save(&args).unwrap_err().code, "LEARNING_DISABLED");
    assert_eq!(
        files.query_progress(&[], &json!({})).unwrap_err().code,
        "LEARNING_DISABLED"
    );
    files.save_learning_settings(true, true).unwrap();
    reply(&files, &mut s, "a", "这是一个圆。");
    assert!(files.learning_state(&[]).unwrap().records.is_empty());
}
