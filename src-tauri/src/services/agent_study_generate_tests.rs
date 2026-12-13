//! 全部资料在内存中合成，不创建知识库、配置或网络连接。
use super::*;
use crate::{
    agent_models::AgentContextUsage,
    ai::{llm::vocabulary::TokenUsage, ToolDefinition},
    services::agent_ports::{AgentFuture, AgentModelReply},
};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

type Answer = fn(usize, &Value) -> Result<String, CommandError>;
struct Mock {
    window: Option<u64>,
    name: &'static str,
    count: AtomicUsize,
    answer: Answer,
}

/// 以真实单轮消息形状测试，未指定容量时走保守窗口。
fn model(window: Option<u64>, answer: Answer) -> Mock {
    Mock {
        window,
        name: "模拟模型",
        count: AtomicUsize::new(0),
        answer,
    }
}

impl AgentModel for Mock {
    /// 让测试可以切换模型并检查缓存隔离。
    fn context_usage(&self) -> AgentContextUsage {
        AgentContextUsage {
            model: self.name.into(),
            context_window: self.window,
            ..Default::default()
        }
    }

    /// 强制经过计量端口，避免实现退回无统计路径。
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: &'a [Value],
        _: &'a [ToolDefinition],
        _: &'a (dyn Fn(&str) + Send + Sync),
        _: &'a (dyn Fn(&str) + Send + Sync),
    ) -> AgentFuture<'a, AgentModelReply> {
        panic!("必须使用计量调用")
    }

    /// 检查每次真实输入预算、独立消息和工具隔离，返回可断言的用量。
    fn call_metered<'a>(
        &'a self,
        system: &'a str,
        messages: &'a [Value],
        tools: &'a [ToolDefinition],
        _: &'a (dyn Fn(&str) + Send + Sync),
        _: &'a (dyn Fn(&str) + Send + Sync),
        _: &'a str,
    ) -> AgentFuture<'a, (AgentModelReply, Option<TokenUsage>)> {
        Box::pin(async move {
            assert!(tools.is_empty());
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0]["role"], "user");
            let input = messages[0]["content"].as_str().unwrap();
            let window = self.window.unwrap_or(8192);
            assert!(estimate(input) + estimate(system) + 32 <= window - window / 4 - window / 10);
            let data: Value = serde_json::from_str(input).unwrap();
            let n = self.count.fetch_add(1, Ordering::SeqCst);
            let text = (self.answer)(n, &data)?;
            Ok((
                AgentModelReply {
                    text,
                    ..Default::default()
                },
                Some(TokenUsage {
                    input_tokens: 45,
                    output_tokens: 12,
                    cache_read_tokens: Some(7),
                    ..Default::default()
                }),
            ))
        })
    }
}

/// 构造可区分顺序的问答，避免相同输入命中请求缓存。
fn records(n: usize, size: usize) -> Vec<String> {
    (0..n)
        .map(|i| json!({"dialogue":[format!("题{i}"), "学".repeat(size)]}).to_string())
        .collect()
}

/// 短会话只请求一次，模型和有序快照变化均必须失效。
#[tokio::test]
async fn short_and_cache_scope() {
    let mut m = model(None, |_, _| Ok("# 定义\n正文".into()));
    let mut cache = Cache::default();
    let mut data = records(2, 10);
    let calls = Mutex::new(Vec::new());
    let report = |event: Event| {
        assert!(event.completed <= event.total);
        assert!(event.estimated_input > 0);
        if let Some(call) = event.call {
            calls.lock().unwrap().push(call);
        }
        Ok(())
    };
    for _ in 0..2 {
        run(&m, &data, &mut cache, &report).await.unwrap();
    }
    assert_eq!(m.count.load(Ordering::SeqCst), 1);
    data.reverse();
    run(&m, &data, &mut cache, &report).await.unwrap();
    m.name = "另一个模型";
    run(&m, &data, &mut cache, &report).await.unwrap();
    let calls = calls.into_inner().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        (
            calls[0].input_tokens,
            calls[0].output_tokens,
            calls[0].cache_read_tokens
        ),
        (Some(45), Some(12), Some(7))
    );
}

/// 逐字复原超长 JSON，覆盖换行、转义、非 BMP 码点和旧上限两侧的尾片。
#[tokio::test]
async fn huge_record_round_trip() {
    for (size, window) in [
        (64_001, Some(512)),
        (200_000, Some(4096)),
        (1_000_000, None),
    ] {
        let text: String = "学🦆\n\"a\\。".chars().cycle().take(size).collect();
        let data = vec![json!({"observation":text}).to_string()];
        let m = model(window, |n, _| Ok(format!("# 片段\n内容{n}")));
        let rebuilt = Mutex::new(String::new());
        let note = run(&m, &data, &mut Cache::default(), &|event| {
            if let Some(call) = event.call.filter(|c| c.stage == "generating") {
                let input: Value = serde_json::from_str(&call.input).unwrap();
                let mut text = rebuilt.lock().unwrap();
                assert_eq!(input[0]["offset"].as_u64(), Some(text.len() as u64));
                text.push_str(input[0]["fragment"].as_str().unwrap());
            }
            Ok(())
        })
        .await
        .unwrap();
        assert!(note.starts_with("# "));
        assert_eq!(rebuilt.into_inner().unwrap(), data[0]);
    }
}

/// 上游要求拆分后第二批三次超时，重新运行只补失败部分和合并。
#[tokio::test(start_paused = true)]
async fn resume_after_timeout() {
    let m = model(None, |n, _| match n {
        0 => Err(CommandError::new("CONTEXT_WINDOW_EXCEEDED", "窗口")),
        2..=4 => Err(CommandError::new("PROVIDER_TIMEOUT", "超时")),
        _ => Ok(format!("# 主题\n内容{n}")),
    });
    let data = records(2, 100);
    let mut cache = Cache::default();
    let events = Mutex::new(Vec::new());
    let report = |e: Event| {
        events.lock().unwrap().push(e);
        Ok(())
    };
    assert_eq!(
        run(&m, &data, &mut cache, &report).await.unwrap_err().code,
        "PROVIDER_TIMEOUT"
    );
    assert_eq!(
        run(&m, &data, &mut cache, &report).await.unwrap(),
        "# 主题\n内容6"
    );
    let events = events.into_inner().unwrap();
    assert_eq!(events.iter().filter(|e| e.stage == "retrying").count(), 2);
    assert_eq!(events.iter().filter(|e| e.call.is_some()).count(), 7);
    assert_eq!(
        events
            .iter()
            .filter_map(|e| e.call.as_ref())
            .filter(|c| c.error.is_some())
            .count(),
        4
    );
}

/// 实际截止错误均需重拆，最小输入仍截断必须报错。
#[tokio::test]
async fn truncation_never_becomes_a_note() {
    for code in [
        "CONTEXT_WINDOW_EXCEEDED",
        "AGENT_INCOMPLETE_RESPONSE",
        "AGENT_STUDY_TRUNCATED",
    ] {
        assert!(needs_split(code));
    }
    assert!(!needs_split("PROVIDER_TOOL_UNSUPPORTED"));
    assert!(!needs_split("PROVIDER_BAD_REQUEST"));
    assert!(transient("PROVIDER_RESPONSE_INCOMPLETE"));
    let m = model(None, |_, _| {
        Err(CommandError::new("AGENT_INCOMPLETE_RESPONSE", "截断"))
    });
    assert_eq!(
        run(&m, &records(1, 900), &mut Cache::default(), &|_| Ok(()))
            .await
            .unwrap_err()
            .code,
        "AGENT_INCOMPLETE_RESPONSE"
    );
    assert!((2..15).contains(&m.count.load(Ordering::SeqCst)));
}

/// 多层合并始终被拒绝时，本地回退必须按原顺序完整保留每章和代码。
#[tokio::test]
async fn rejected_merges_keep_all_chapters() {
    let m = model(Some(1024), |_, data| {
        if data[0].is_string() {
            return Err(CommandError::new("AGENT_INCOMPLETE_RESPONSE", "截断"));
        }
        assert_eq!(data.as_array().unwrap().len(), 1);
        let title = data[0]["dialogue"][0].as_str().unwrap();
        Ok(format!("# {title}\n正文\n```\n# 注释\n```"))
    });
    let result = run(&m, &records(100, 320), &mut Cache::default(), &|_| Ok(()))
        .await
        .unwrap();
    let expected = (0..100)
        .map(|i| format!("\n\n## 题{i}\n正文\n```\n# 注释\n```"))
        .collect::<String>();
    assert_eq!(result, format!("# 学习笔记{expected}"));
}

/// 无效章节、混合空标记和全部空标记必须区分，不能把部分结果提交。
#[tokio::test]
async fn invalid_or_partial_is_not_success() {
    for text in ["", "# 标题", "# 标题\n## 空节", "正文", "# 标题\n\0内容"] {
        assert!(validate(text, false, false).is_err());
    }
    assert!(validate("# 标题\n正文", true, false).is_err());
    assert!(validate("NO_STUDY", false, true).is_err());
    let empty = model(None, |_, _| Ok("NO_STUDY".into()));
    assert_eq!(
        run(&empty, &records(1, 10), &mut Cache::default(), &|_| Ok(()))
            .await
            .unwrap_err()
            .code,
        "AGENT_STUDY_EMPTY"
    );
    let mixed = model(Some(1024), |n, _| {
        Ok(if n == 0 {
            "NO_STUDY"
        } else {
            "# 主题\n正文"
        }
        .into())
    });
    assert_eq!(
        run(&mixed, &records(2, 320), &mut Cache::default(), &|_| Ok(()))
            .await
            .unwrap_err()
            .code,
        "AGENT_INVALID_REPLY"
    );
}

/// 请求前和返回后均可撤销，回调错误码即使看似瞬时失败也不能再调用。
#[tokio::test]
async fn cancellation_is_authoritative() {
    for after in [false, true] {
        let m = model(None, |_, _| Ok("# 主题\n正文".into()));
        let mut cache = Cache::default();
        let error = run(&m, &records(1, 20), &mut cache, &|e| {
            if e.stage == "generating" && e.call.is_some() == after {
                return Err(CommandError::new("PROVIDER_TIMEOUT", "已取消"));
            }
            Ok(())
        })
        .await
        .unwrap_err();
        assert_eq!(error.message, "已取消");
        assert_eq!(m.count.load(Ordering::SeqCst), after as usize);
        assert!(cache.requests.is_empty());
    }
}
