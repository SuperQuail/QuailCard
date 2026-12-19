// 使用临时 Vault 的真实预览、版本检查和写入，仅替换模型与窗口。
struct RunCards(crate::storage::Storage);

impl AgentCards for RunCards {
    /// 目标证据读取与工具共用同一临时库。
    fn matches_revision(&self, path: &str, revision: u64, scope: &[String]) -> bool {
        self.0
            .card_tool("list_cards", &json!({"path":path}), scope)
            .is_ok_and(|v| v["revision"] == revision)
    }

    /// 禁止跳过保存握手，预览阶段若提前锁编辑器立即失败。
    fn execute_in_run(
        &self,
        control: &AgentControl,
        name: &str,
        args: &Value,
        scope: &[String],
    ) -> Result<Value, CommandError> {
        assert_eq!(scope, ["a.md", "b.md"]);
        assert_eq!(control.pending_write().is_none(), args["dryRun"] == true);
        assert!(!control.is_cancelled());
        self.0.card_tool(name, args, scope)
    }

    /// 模型的显式试算可直接读取，真实删除不得退回原生弹窗端口。
    fn manage<'a>(
        &'a self,
        name: &'a str,
        args: &'a Value,
        scope: &'a [String],
    ) -> AgentFuture<'a, Value> {
        Box::pin(async move {
            assert_eq!(args["dryRun"], true);
            self.0.card_tool(name, args, scope)
        })
    }
}

/// 轮询与真实窗口保持相同约束，保存请求若早于删除决定则无法交互。
async fn wait_card_preview(control: &AgentControl) -> crate::agent_models::PendingCardConfirmation {
    loop {
        let state = control.snapshot();
        assert_eq!(state.state, "running");
        assert!(state.pending_write.is_none());
        if let Some(preview) = state.pending_card_confirmation {
            return preview;
        }
        tokio::task::yield_now().await;
    }
}

/// 保存时必须仍为批准的同一操作，等待至后端释放编辑器。
async fn acknowledge_card_write(control: &AgentControl, operation: &str) {
    while control.pending_write().is_none() {
        assert_eq!(control.snapshot().state, "running");
        tokio::task::yield_now().await;
    }
    assert!(control.snapshot().pending_card_confirmation.is_none());
    assert_eq!(control.pending_write().unwrap().operation, operation);
    control.acknowledge(operation).await.unwrap();
}

/// 构造多张带格式的问题，使用真实 ID，避免伪造摘要绕开预览。
async fn confirmation_vault() -> (RunCards, TempDir, TempDir, Value) {
    let (storage, config, vault) = crate::storage::testutil::test_storage().await;
    for path in ["a.md", "b.md"] {
        std::fs::write(vault.path().join(path), "资料").unwrap();
    }
    let cards = (0..7)
        .map(|i| json!({"kind":"qa","front":format!("**问题**  \n <b>{i}</b>"),"back":"答"}))
        .collect::<Vec<_>>();
    let seed = storage
        .card_tool("create_cards", &json!({"path":"a.md","cards":cards}), &[])
        .unwrap();
    (RunCards(storage), config, vault, seed)
}

/// 完整运行工具循环并模拟界面决定，重复请求、提前握手和串窗口均不得影响本次授权。
async fn card_turn(
    cards: &RunCards,
    vault: &TempDir,
    calls: Vec<AgentCall>,
    decision: &str,
) -> (AgentSession, Value) {
    let files = AgentFiles::new(vault.path()).unwrap();
    let mut session = files.create_session().unwrap();
    let input = AgentInput {
        session_id: session.id.clone(),
        request_id: uuid::Uuid::now_v7().to_string(),
        content: "整理卡片".into(),
        provider_id: "test".into(),
        selected_paths: vec!["a.md".into(), "b.md".into()],
        images: vec![],
        quote_message_id: None,
    };
    let tasks = AgentTasks::default();
    let (control, _) = tasks
        .register(
            "main",
            &vault.path().to_string_lossy(),
            &input.request_id,
            &session.id,
        )
        .unwrap();
    assert!(tasks.get("other", &input.request_id).is_err());
    assert!(tasks.get("main", "other-run").is_err());
    let model = FakeModel {
        replies: Mutex::new(VecDeque::from([
            multi_reply(calls),
            AgentModelReply {
                text: "结束".into(),
                ..Default::default()
            },
        ])),
    };
    let work = async {
        let result = execute(
            AgentPorts {
                model: &model,
                repository: &files,
                learning: &FakeLearning,
                video: &FakeVideo,
                dictionary: &FakeDictionary,
                cards,
                word_groups: &TEST_WORD_GROUPS,
            },
            &mut session,
            &input,
            &control,
        )
        .await;
        control.complete(result.as_ref().err());
        if !control.is_cancelled() {
            result.unwrap();
        }
    };
    let ui = async {
        let pending = wait_card_preview(&control).await;
        let operation = &pending.operation_id;
        let wire = serde_json::to_value(control.snapshot()).unwrap();
        let summary = wire["pendingCardConfirmation"].clone();
        assert_eq!(summary["operationId"], operation.as_str());
        assert_eq!(summary["path"], "a.md");
        assert_eq!(summary.as_object().unwrap().len(), 6);
        assert!(control.acknowledge(operation).await.is_err());
        assert!(control.resolve_card_confirmation("wrong", true).is_err());
        assert!(control.snapshot().pending_card_confirmation.is_some());
        if decision == "stop" {
            control.cancel();
        } else {
            control
                .resolve_card_confirmation(operation, decision != "reject")
                .unwrap();
        }
        assert!(control.resolve_card_confirmation(operation, true).is_err());
        assert!(control.snapshot().pending_card_confirmation.is_none());
        if matches!(decision, "stop" | "reject") {
            assert!(control.pending_write().is_none());
        } else {
            while control.pending_write().is_none() {
                tokio::task::yield_now().await;
            }
            match decision {
                "stop-saving" => control.cancel(),
                "a.md" | "b.md" => {
                    std::fs::write(vault.path().join(decision), "编辑器保存新版本").unwrap();
                    acknowledge_card_write(&control, operation).await;
                }
                _ => acknowledge_card_write(&control, operation).await,
            }
        }
        summary
    };
    let (_, summary) =
        tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(work, ui) })
            .await
            .unwrap();
    assert!(control.pending_write().is_none());
    assert!(control.snapshot().pending_card_confirmation.is_none());
    assert!(control
        .resolve_card_confirmation(summary["operationId"].as_str().unwrap(), true)
        .is_err());
    if decision == "reject" {
        assert_eq!(model.replies.lock().unwrap().len(), 1);
    }
    (session, summary)
}

/// 批准仅适用于当次操作；同一张卡永久清除必须再次预览并独立决定。
#[tokio::test]
async fn approved_trash_and_permanent_require_separate_decisions() {
    let (cards, _config, vault, seed) = confirmation_vault().await;
    let mut args =
        json!({"path":"a.md","cardId":seed["changes"][0]["cardId"],"confirmDelete":true});
    let (session, trash) = card_turn(
        &cards,
        &vault,
        reply("delete_card", args.clone()).calls,
        "approve",
    )
    .await;
    assert_eq!(trash["action"], "trash");
    assert_eq!(trash["titles"], json!(["问题 0"]));
    let message = session.messages.iter().find(|m| m.kind == "card").unwrap();
    assert_eq!(message.data["state"], "deleted");
    assert!(message.data["front"].as_str().unwrap().contains("问题"));
    args["mode"] = json!("permanent");
    let (_, permanent) = card_turn(
        &cards,
        &vault,
        reply("delete_card", args.clone()).calls,
        "approve",
    )
    .await;
    assert_eq!(permanent["action"], "permanent");
    assert_ne!(permanent["operationId"], trash["operationId"]);
    args["mode"] = json!("restore");
    args["dryRun"] = json!(true);
    assert!(cards.0.card_tool("delete_card", &args, &[]).is_err());
}

/// 拒绝阻断同批重复调用；等待确认、等待保存和保存后版本冲突均不修改卡片。
#[tokio::test]
async fn card_refusal_stop_and_stale_version_leave_disk_untouched() {
    for decision in ["reject", "stop", "stop-saving", "a.md"] {
        let (cards, _config, vault, seed) = confirmation_vault().await;
        let mirror = vault.path().join(".quailcard/a.json");
        let before = std::fs::read(&mirror).unwrap();
        let args =
            json!({"path":"a.md","cardId":seed["changes"][0]["cardId"],"confirmDelete":true});
        let mut calls = reply("delete_card", args.clone()).calls;
        if decision == "reject" {
            calls.push(AgentCall {
                id: "repeat".into(),
                name: "delete_card".into(),
                arguments: args,
            });
        }
        let (session, _) = card_turn(&cards, &vault, calls, decision).await;
        assert_eq!(std::fs::read(mirror).unwrap(), before);
        if decision == "a.md" {
            assert!(serde_json::to_string(&session)
                .unwrap()
                .contains("CARD_REVISION_CONFLICT"));
        }
    }
}

/// 只展示回收项前五个标题，批次总量包含移动，目标变化时整批回滚。
#[tokio::test]
async fn mixed_card_confirmation_binds_target_and_counts_real_changes() {
    for decision in ["b.md", "approve"] {
        let (cards, _config, vault, seed) = confirmation_vault().await;
        let mut ops = seed["changes"]
            .as_array()
            .unwrap()
            .iter()
            .take(6)
            .map(|c| json!({"action":"delete","cardId":c["cardId"]}))
            .collect::<Vec<_>>();
        ops.push(
            json!({"action":"move","cardId":seed["changes"][6]["cardId"],"targetPath":"b.md"}),
        );
        let args = json!({"path":"a.md","operations":ops,"expectedRevision":seed["revision"],"confirmDelete":true});
        let (_, summary) = card_turn(
            &cards,
            &vault,
            reply("batch_edit_cards", args).calls,
            decision,
        )
        .await;
        assert_eq!(summary["count"], 6);
        assert_eq!(summary["totalChanges"], 7);
        assert_eq!(
            summary["titles"],
            json!(["问题 0", "问题 1", "问题 2", "问题 3", "问题 4"])
        );
        let listed = cards
            .0
            .card_tool("list_cards", &json!({"path":"a.md"}), &[])
            .unwrap();
        assert_eq!(
            listed["items"].as_array().unwrap().len(),
            if decision == "approve" { 0 } else { 7 }
        );
    }
}
