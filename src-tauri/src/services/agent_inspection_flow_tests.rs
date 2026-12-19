//! 用真实工具调度、临时资料和可观察的请求替身联合验证展示、重试和学习落盘。
use super::*;
use crate::agent_public_history::inspection::inspect;

struct ObservedModel {
    replies: Mutex<VecDeque<AgentModelReply>>,
    requests: Mutex<Vec<(Vec<Value>, Vec<String>)>>,
}

impl AgentModel for ObservedModel {
    /// 从下次模型请求现场取出工具数据，不复用被测试的历史投影来制造预期值。
    fn call<'a>(
        &'a self,
        _: &'a str,
        history: &'a [Value],
        definitions: &'a [ToolDefinition],
        _: &'a (dyn Fn(&str) + Send + Sync),
        _: &'a (dyn Fn(&str) + Send + Sync),
    ) -> AgentFuture<'a, AgentModelReply> {
        let names = definitions.iter().map(|d| d.name.to_string()).collect();
        self.requests
            .lock()
            .unwrap()
            .push((history.to_vec(), names));
        Box::pin(async move {
            Ok(self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("没有更多模拟请求"))
        })
    }
}

/// 每一轮都使用真实 begin、执行、收尾、重开流程。
async fn run_message(
    files: &AgentFiles,
    session: &mut AgentSession,
    content: &str,
    replies: Vec<AgentModelReply>,
) -> Vec<(Vec<Value>, Vec<String>)> {
    let input = AgentInput {
        session_id: session.id.clone(),
        request_id: uuid::Uuid::now_v7().to_string(),
        content: content.into(),
        provider_id: "fixture".into(),
        selected_paths: Vec::new(),
        images: Vec::new(),
        quote_message_id: None,
    };
    let tasks = AgentTasks::default();
    let (control, _) = tasks
        .register("main", "isolated", &input.request_id, &session.id)
        .unwrap();
    let model = ObservedModel {
        replies: Mutex::new(replies.into()),
        requests: Mutex::default(),
    };
    let cards = FakeCards::default();
    execute(
        AgentPorts {
            model: &model,
            repository: files,
            learning: &FakeLearning,
            video: &FakeVideo,
            dictionary: &FakeDictionary,
            cards: &cards,
            word_groups: &TEST_WORD_GROUPS,
        },
        session,
        &input,
        &control,
    )
    .await
    .unwrap();
    *session = files.session(&session.id).unwrap();
    model.requests.into_inner().unwrap()
}

/// 只返回可见消息，不在模拟参数中声明任何学习来源。
fn answer(text: &str) -> AgentModelReply {
    AgentModelReply {
        text: text.into(),
        ..Default::default()
    }
}

#[tokio::test]
/// 先提问，下一轮只答 B。错误可修正，成功后能查询，并核对每张卡的首次实际回传。
async fn inspection_matches_observed_tool_output_and_memory() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut session = files.create_session().unwrap();
    run_message(
        &files,
        &mut session,
        "来考我 Java",
        vec![answer("第一题，A 还是 B？")],
    )
    .await;
    let invalid = reply(
        "record_learning_progress",
        json!({"subject":"Java","topic":"特性"}),
    );
    let valid = reply(
        "record_learning_progress",
        json!({"subject":"Java","topic":"特性","covered":[],"evidence":["选择 B"],"nextSteps":[],"corrections":[],"difficulties":[]}),
    );
    let requests = run_message(
        &files,
        &mut session,
        "B",
        vec![invalid, valid, answer("选对了。")],
    )
    .await;
    let public = files.public_session(&session.id).unwrap();
    let rows = public
        .messages
        .iter()
        .filter(|m| m.kind == "tool_calls")
        .map(|m| &m.data["rows"][0])
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["errorCode"], "LEARNING_EMPTY_CONTENT");
    assert_eq!(rows[1]["state"], "ok");
    for (i, row) in rows.iter().enumerate() {
        let detail = inspect(&session, row["id"].as_str().unwrap()).unwrap();
        let observed = requests[i + 1]
            .0
            .iter()
            .rev()
            .find(|m| m["role"] == "tool")
            .unwrap();
        let expected: Value = serde_json::from_str(observed["content"].as_str().unwrap()).unwrap();
        assert_eq!(detail.sent, Some(expected));
        assert_eq!(detail.arguments.unwrap()["topic"], "特性");
    }
    let found = files
        .query_progress(&[], &json!({"topic":"特性","include":["evidence"]}))
        .unwrap();
    assert_eq!(found["results"][0]["evidence"][0], "选择 B");
}

#[tokio::test]
/// 连续相同校验失败后只抑制出错工具，正常读取和随后的修正仍可执行。
async fn repeat_is_suppressed_and_corrected_input_can_run() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut session = files.create_session().unwrap();
    let mut replies: Vec<_> = (0..3)
        .map(|_| reply("read_note", json!({"limit":0})))
        .collect();
    replies.push(reply("search_notes", json!({"query":"示例"})));
    replies.push(answer("没有匹配项。"));
    let requests = run_message(&files, &mut session, "查示例", replies).await;
    assert!(!requests[3].1.iter().any(|n| n == "read_note"));
    assert!(requests[4].1.iter().any(|n| n == "read_note"));
    let public = files.public_session(&session.id).unwrap();
    let rows = public
        .messages
        .iter()
        .filter(|m| m.kind == "tool_calls")
        .collect::<Vec<_>>();
    assert_eq!(rows[2].data["rows"][0]["errorCode"], "TOOL_REPEAT_BLOCKED");
    assert_eq!(rows[3].data["rows"][0]["state"], "ok");
}
