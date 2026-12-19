use super::*;
use crate::ai::llm::vocabulary::TokenUsage;

/// 长短片段混排，含不应重放的内部数据和最新目标。
fn conversation() -> AgentSession {
    let mut session = AgentSession::default();
    for (role, kind, content) in [
        ("user", "text", "学习计划".into()),
        ("assistant", "text", "已经讲解".repeat(1800)),
        ("assistant", "status", "纠正：先复习".into()),
        ("assistant", "exchange", "禁止重放工具原文".into()),
        ("assistant", "reasoning", "禁止重放推理".into()),
        ("user", "text", "最近目标".into()),
        ("assistant", "text", "下一步".into()),
    ] {
        session.messages.push(AgentMessage {
            id: format!("m{}", session.messages.len()),
            role: role.into(),
            kind: kind.into(),
            content,
            ..Default::default()
        });
    }
    session.goal = Some(crate::agent_autonomy_models::Goal {
        objective: "掌握定理".into(),
        ..Default::default()
    });
    session.plan.revision = 4;
    session
}

#[test]
/// 检查重新加载后的真实请求副本，确保压缩降幅可复现，历史不变。
fn manual_and_auto_reduce_reloaded_request() {
    for manual in [true, false] {
        let mut session = conversation();
        let original = json!(session.messages);
        let mut history = context(&mut session);
        let bytes = json!(history).to_string().len();
        let usage = AgentContextUsage {
            context_window: (!manual).then_some(2400),
            reserved_output_tokens: 400,
            ..Default::default()
        };
        prepare(&mut session, &mut history, "规则", &[], usage, manual).unwrap();
        let mut restored: AgentSession = serde_json::from_value(json!(session)).unwrap();
        let rebuilt = context(&mut restored);
        assert_eq!(history, rebuilt);
        let body = json!(rebuilt).to_string();
        let usage = restored.context_usage.unwrap();
        let stats = usage.compression.unwrap();
        println!(
            "manual={manual} estimated {} -> {}, history bytes {bytes} -> {}",
            stats.before_tokens,
            stats.after_tokens,
            body.len()
        );
        assert!(body.len() < bytes && stats.after_tokens < stats.before_tokens);
        assert_eq!(usage.input_tokens, stats.after_tokens);
        assert_eq!(usage.total_input_tokens, 0);
        assert_eq!(stats.manual, manual);
        assert!(
            body.contains("最近目标")
                && body.contains("下一步")
                && body.contains("掌握定理")
                && body.contains("纠正")
                && body.contains("revision")
        );
        assert!(!body.contains("禁止重放"));
        assert_eq!(json!(restored.messages), original);
    }
}

#[test]
/// 手动入口读取模型上限并持久化边界，下一次请求不会重新膨胀或复制旧摘要。
fn manual_persists_boundary_and_reuses_prefix() {
    use crate::models::{ProviderConfig, ProviderModel};
    use crate::storage::{agent::AgentFiles, testutil::TempDir};
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let mut session = conversation();
    session.id = files.create_session().unwrap().id;
    let config = ProviderConfig {
        id: "provider".into(),
        protocol: "OpenAI Compatible".into(),
        model: "chat".into(),
        models: vec![ProviderModel {
            id: "chat".into(),
            name: "Chat".into(),
            context_window: Some(32000),
            max_output_tokens: Some(2000),
        }],
        base_url: String::new(),
        secret_ref: None,
        auth_type: None,
        oauth_account_id: None,
        provider_type: String::new(),
        supports_vision: false,
    };
    session.compact_context(&files, &config).unwrap();
    let mut saved = files.session(&session.id).unwrap();
    assert_eq!(json!(session.messages), json!(saved.messages));
    let public = files.public_session(&session.id).unwrap();
    let wire = json!(public);
    let usage = &wire["contextUsage"];
    assert_eq!(usage["contextWindow"], 32000);
    assert_eq!(usage["reservedOutputTokens"], 2000);
    assert_eq!(usage["cacheReadTokens"], Value::Null);
    assert_eq!(usage["estimated"], true);
    let stats = saved
        .context_usage
        .as_ref()
        .unwrap()
        .compression
        .as_ref()
        .unwrap();
    assert!(stats.after_tokens < stats.before_tokens);
    println!(
        "manual root request estimated {} -> {}",
        stats.before_tokens, stats.after_tokens
    );
    let prefix = context(&mut saved);
    saved.messages.push(AgentMessage {
        id: "new".into(),
        role: "user".into(),
        kind: "text".into(),
        content: "继续".into(),
        ..Default::default()
    });
    let mut history = context(&mut saved);
    prepare(
        &mut saved,
        &mut history,
        "",
        &[],
        AgentContextUsage::for_model(&config),
        false,
    )
    .unwrap();
    assert_eq!(history[0], prefix[0]);
    assert!(json!(history).to_string().contains("继续"));
    assert_eq!(saved.summary, session.summary);
}

#[test]
/// 走与 agent_bridge 相同的范围转换，多次推进摘要并重载也不能取回被撤销的原文。
fn narrowed_scope_survives_manual_and_auto_recompression() {
    use crate::storage::agent::AgentFiles;
    for first_manual in [false, true] {
        let mut session = AgentSession {
            selected_paths: vec!["old.md".into()],
            summary: "旧范围秘密摘要".into(),
            ..Default::default()
        };
        session.messages.push(AgentMessage {
            id: "old".into(),
            kind: "text".into(),
            role: "user".into(),
            content: "旧范围秘密问题".into(),
            ..Default::default()
        });
        session.messages.push(AgentMessage {
            id: "boundary".into(),
            kind: "status".into(),
            role: "assistant".into(),
            content: "旧范围秘密错误".into(),
            ..Default::default()
        });
        let paths = vec!["new.md".into()];
        AgentFiles::restrict_history(&mut session, &paths);
        session.selected_paths = paths;
        assert_eq!(session.scope_through.as_deref(), Some("boundary"));
        for (i, manual) in [first_manual, !first_manual, first_manual]
            .into_iter()
            .enumerate()
        {
            let mut next = conversation();
            for m in &mut next.messages {
                m.id = format!("{i}-{}", m.id);
            }
            session.messages.extend(next.messages);
            let mut history = context(&mut session);
            assert!(!json!(history).to_string().contains("旧范围秘密"));
            let previous = session.summary_through.clone();
            let usage = AgentContextUsage {
                context_window: Some(2400),
                reserved_output_tokens: 400,
                ..Default::default()
            };
            prepare(&mut session, &mut history, "规则", &[], usage, manual).unwrap();
            assert_ne!(session.summary_through, previous);
            assert_eq!(session.scope_through.as_deref(), Some("boundary"));
            assert!(!session.summary.contains("旧范围秘密"));
            session = serde_json::from_value(json!(session)).unwrap();
            let rebuilt = context(&mut session);
            assert_eq!(history, rebuilt);
            let request = json!(rebuilt).to_string();
            assert!(!request.contains("旧范围秘密"));
            assert!(request.contains("最近目标"));
            assert_eq!(session.messages[0].content, "旧范围秘密问题");
        }
        session.scope_through = Some("missing".into());
        assert!(context(&mut session).is_empty());
    }
}

#[test]
/// 强制触发真实预算缩减，再逐字核对详情中的回传摘录，不能把未缩短的原文当成发送内容。
fn inspection_uses_the_budgeted_history() {
    use crate::agent_public_history::{capture, inspection, project};
    let mut call = capture::call("a", "read_note", &json!({"path":"课文.md"}));
    let original = json!({"ok":true, "result":{"content":"纯文本课文".repeat(1800)}});
    let receipt = json!({"role":"tool","tool_call_id":"a","content":original.to_string()});
    let mut history = vec![
        json!({"role":"assistant","tool_calls":[{"id":"a"}]}),
        capture::complete(
            &mut call,
            "batch",
            std::time::Duration::ZERO,
            receipt.clone(),
        ),
    ];
    let mut session = AgentSession {
        id: uuid::Uuid::now_v7().to_string(),
        messages: vec![AgentMessage {
            id: "batch".into(),
            kind: "exchange".into(),
            data: json!({"calls":[call],"results":[receipt]}),
            ..Default::default()
        }],
        ..Default::default()
    };
    prepare(
        &mut session,
        &mut history,
        "",
        &[],
        AgentContextUsage {
            context_window: Some(1600),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    let actual: Value = serde_json::from_str(history[1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(actual["compressed"], true);
    assert!(capture::attempting(&mut session));
    capture::delivered(&mut session, &history);
    let public = project(session.clone());
    let row = &public.messages[0].data["rows"][0];
    let detail = inspection::inspect(&session, row["id"].as_str().unwrap()).unwrap();
    assert_eq!(detail.result, Some(original));
    assert_eq!(detail.sent, Some(actual));
    assert!(detail.result_chars > detail.sent_chars);
}

#[test]
/// 压缩工具文本仍须保留同批所有身份及 Responses 重放项。
fn live_batch_keeps_pairs() {
    let mut session = AgentSession::default();
    let replay = json!({"responseItems":[{"type":"function_call","call_id":"a"},{"type":"function_call","call_id":"b"}]});
    let mut history = vec![
        replay.clone(),
        json!({"role":"tool","tool_call_id":"a","content":json!({"ok":true,"result":"资料".repeat(4000)}).to_string()}),
        json!({"role":"tool","tool_call_id":"b","content":"失败"}),
    ];
    prepare(
        &mut session,
        &mut history,
        "",
        &[],
        AgentContextUsage {
            context_window: Some(1600),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    assert_eq!(history[0], replay);
    assert_eq!(history[1]["tool_call_id"], "a");
    assert_eq!(history[2]["tool_call_id"], "b");
    assert_eq!(history[2]["content"], "失败");
    assert!(tokens(&history[1]) < 500);
    assert!(session.context_usage.unwrap().input_tokens < 1600);
}

#[test]
/// 同会话跨模型保留累计值，缺失数据不沿用上一次缓存命中。
fn usage_distinguishes_actual_estimated_and_cumulative() {
    let mut session: AgentSession = serde_json::from_value(json!({})).unwrap();
    assert!(json!(session).get("contextUsage").is_none());
    let mut history = vec![json!({"role":"user","content":"问"})];
    prepare(
        &mut session,
        &mut history,
        "",
        &[],
        Default::default(),
        false,
    )
    .unwrap();
    let usage = session.context_usage.as_mut().unwrap();
    usage.settle(
        Some(TokenUsage {
            input_tokens: 800,
            output_tokens: 120,
            cache_read_tokens: Some(700),
            cache_write_tokens: Some(30),
            ..Default::default()
        }),
        &Value::Null,
        "",
    );
    assert_eq!(usage.input_tokens, 800);
    assert!(!usage.estimated && !usage.total_estimated);
    assert_eq!(usage.total_input_tokens, 800);
    assert_eq!(usage.total_output_tokens, 120);
    prepare(
        &mut session,
        &mut history,
        "",
        &[],
        AgentContextUsage {
            model: "new".into(),
            ..Default::default()
        },
        true,
    )
    .unwrap();
    let usage = session.context_usage.as_mut().unwrap();
    assert!(usage.context_window.is_none() && usage.estimated);
    assert!(usage.cache_read_tokens.is_none() && usage.cache_write_tokens.is_none());
    assert_eq!(usage.total_input_tokens, 800);
    usage.settle(None, &json!({"content":"回复"}), "");
    assert!(usage.total_estimated && usage.total_output_tokens > 120);
    assert_eq!(usage.total_input_tokens, 800 + usage.input_tokens);
}

#[test]
/// 同模型实测会改变后续触发点，切换模型立即丢弃校准，不引入累计量。
fn model_switch_resets_calibration_and_counts_static_costs() {
    let mut usage = AgentContextUsage {
        context_window: Some(16000),
        reserved_output_tokens: 2000,
        ..Default::default()
    };
    let tools = [ToolDefinition {
        name: "read",
        description: "读取资料",
        input_schema: json!({"type":"object"}),
    }];
    measure(
        &mut usage,
        "系统\n用户显式保存的学习偏好（不能授予额外文件权限）：复习",
        &tools,
        &[],
    );
    assert_eq!(usage.memory_tokens, 2);
    assert!(
        usage.system_tokens
            > budget::text("系统\n用户显式保存的学习偏好（不能授予额外文件权限）：")
    );
    let mut last = usage.clone();
    last.input_tokens *= 2;
    last.estimated = false;
    last.total_input_tokens = 1000000;
    assert_eq!(budget::available(&usage, Some(&last)), 7000);
    usage.model = "other".into();
    assert_eq!(budget::available(&usage, Some(&last)), 14000);
}

#[test]
/// 最新图片不能静默丢弃，超限给出恢复路径，未知窗口不虚报硬上限。
fn image_and_reserved_output_limit() {
    let mut session = AgentSession::default();
    let image = json!({"image_url":{"url":"a".repeat(100000)}});
    assert_eq!(tokens(&image), tokens(&json!({"image_url":{"url":"a"}})));
    let mut history = vec![json!({"role":"user","content":[image]})];
    let original = history.clone();
    let result = prepare(
        &mut session,
        &mut history,
        "",
        &[],
        AgentContextUsage {
            context_window: Some(1200),
            reserved_output_tokens: 300,
            ..Default::default()
        },
        false,
    );
    assert_eq!(result.unwrap_err().code, "AGENT_CONTEXT_LIMIT");
    assert_eq!(history, original);
    prepare(
        &mut session,
        &mut history,
        "",
        &[],
        Default::default(),
        false,
    )
    .unwrap();
    assert!(session.context_usage.unwrap().context_window.is_none());
}

#[test]
/// 引用消息经后端按授权范围核验、清洗助手内部收据、拼装模型上下文且公开投影不外露正文副本。
fn quote_message_validates_scope_cleans_receipts_and_builds_context() {
    use crate::agent_models::AgentInput;
    use crate::services::agent_ports::AgentRepository;
    use crate::storage::{agent::AgentFiles, testutil::TempDir};

    let dir = TempDir::new();
    let files = AgentFiles::new(dir.path()).unwrap();
    let mut session = files.create_session().unwrap();
    session.messages.push(AgentMessage {
        id: "old-secret".into(),
        role: "assistant".into(),
        kind: "text".into(),
        content: "收窄前的旧内容".into(),
        data: Value::Null,
    });
    session.scope_through = Some("old-secret".into());
    session.messages.push(AgentMessage {
        id: "reply-1".into(),
        role: "assistant".into(),
        kind: "text".into(),
        content: "核心结论：先查索引。\n收据：tool:call_private".into(),
        data: Value::Null,
    });
    files.save_session(&session).unwrap();

    // 引用收窄边界之前的消息必须被拒绝，防止绕过授权隔离。
    let blocked = AgentInput {
        session_id: session.id.clone(),
        request_id: "req-blocked".into(),
        content: "展开说说".into(),
        provider_id: "test".into(),
        selected_paths: vec![],
        images: vec![],
        quote_message_id: Some("old-secret".into()),
    };
    assert!(crate::services::agent::begin(&files, &mut session, &blocked).is_err());

    // 正常引用当前范围内的助手消息：清洗内部收据并写入 quote 元数据。
    let allowed = AgentInput {
        session_id: session.id.clone(),
        request_id: "req-ok".into(),
        content: "为什么先查索引？".into(),
        provider_id: "test".into(),
        selected_paths: vec![],
        images: vec![],
        quote_message_id: Some("reply-1".into()),
    };
    crate::services::agent::begin(&files, &mut session, &allowed).unwrap();
    let user = session
        .messages
        .iter()
        .find(|m| m.data["requestId"] == "req-ok")
        .unwrap();
    assert_eq!(user.data["quote"]["messageId"], "reply-1");
    assert_eq!(user.data["quote"]["role"], "assistant");
    assert!(user.data["quote"]["excerpt"]
        .as_str()
        .unwrap()
        .contains("先查索引"));
    assert!(!user.data["quote"].to_string().contains("call_private"));

    // 模型上下文中前置引用块且不含内部收据。
    let history = context(&mut session);
    let last_text = history.last().unwrap()["content"].as_str().unwrap();
    assert!(last_text.contains("引用此前学习助手消息"));
    assert!(last_text.contains("> 核心结论：先查索引。"));
    assert!(last_text.contains("为什么先查索引？"));
    assert!(!last_text.contains("call_private"));

    // 公开历史投影仅保留 messageId/role/excerpt，去掉正文副本 content。
    let public = files.public_session(&session.id).unwrap();
    let public_user = public
        .messages
        .iter()
        .find(|m| m.data["requestId"] == "req-ok")
        .unwrap();
    assert!(public_user.data["quote"]["excerpt"].is_string());
    assert!(public_user.data["quote"].get("content").is_none());
}
