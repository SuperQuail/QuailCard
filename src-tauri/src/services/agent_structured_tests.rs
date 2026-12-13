#[tokio::test]
/// 自定义复习只能收窄所选资料，卡片 ID 不能取代资料授权。
async fn custom_review_keeps_selected_paths() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    files
        .change(&uuid::Uuid::now_v7().to_string(), "a.md", "资料", None)
        .unwrap();
    let session = execute_fixture(
        &files,
        vec!["a.md".into()],
        vec![reply(
            "start_review",
            json!({
                "mode":"cards", "cardIds":["abc"], "limit":1, "order":"input", "practiceOnly":true
            }),
        )],
    )
    .await;
    let data = &session
        .messages
        .iter()
        .find(|m| m.kind == "review")
        .unwrap()
        .data;
    assert_eq!(data["paths"], json!(["a.md"]));
    assert_eq!(data["cardIds"], json!(["abc"]));
    assert_eq!(data["practiceOnly"], true);
    assert_eq!(data["order"], "input");
    assert_eq!(data["limit"], 1);
    let cards = FakeCards::default();
    let groups = FakeWordGroups::with_existing(None);
    let scope = vec!["a.md".into()];
    let mut context = word_group_context(&files, &cards, &groups, "review");
    context.scope = &scope;
    let tool = tools::registry()
        .into_iter()
        .find(|t| t.spec.name == "start_review")
        .unwrap();
    for args in [
        json!({"mode":"cards"}),
        json!({"mode":"random", "limit":0}),
        json!({"mode":"today", "paths":["b.md"]}),
        json!({"mode":"new", "order":"unknown"}),
    ] {
        assert!((tool.handler)(&context, &args).is_err());
    }
}

#[test]
/// 两种更新工具都支持稳定身份和删除确认，新建工具不接受指定身份。
fn structured_update_schema_limits_identity_to_updates() {
    let registry = tools::registry();
    for (name, key) in [("word_group", "words"), ("card_deck", "cards")] {
        for action in ["update", "create"] {
            let tool = registry
                .iter()
                .find(|t| t.spec.name == format!("{action}_{name}"))
                .unwrap();
            let props = &tool.spec.schema["properties"];
            let fields = &props[key]["items"]["properties"];
            assert_eq!(fields.get("cardId").is_some(), action == "update");
            assert_eq!(
                fields.get("pageId").is_some(),
                action == "update" && key == "words"
            );
            if action == "update" {
                assert_eq!(props["missingCardPolicy"]["default"], "keep");
                assert_eq!(props["confirmDelete"]["type"], "boolean");
            }
        }
    }
}

#[tokio::test]
/// 验证失败时无写入，授权后改题保留身份、缺页保留原文。
async fn deck_update_requires_confirmation_and_retains_pages() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let cards = FakeCards::default();
    let groups = FakeWordGroups::for_root(root.path());
    let operation = uuid::Uuid::now_v7().to_string();
    let context = word_group_context(&files, &cards, &groups, &operation);
    let path = "题库.qdeck";
    let original = r#"{"formatVersion":1,"cards":[{"id":"a","front":"Q","back":"A"},{"id":"b","front":"R","back":"B"}]}"#;
    std::fs::write(root.path().join(path), original).unwrap();
    let handler = tools::registry()
        .into_iter()
        .find(|t| t.spec.name == "update_card_deck")
        .unwrap()
        .async_handler
        .unwrap();
    let mut args = json!({"path":path,"expectedHash":files.read(path).unwrap()["hash"],
        "missingCardPolicy":"delete","cards":[{"cardId":"a","kind":"qa","front":"New","back":"A"}]});
    assert!(handler(&context, &args).await.is_err());
    assert_eq!(
        std::fs::read_to_string(root.path().join(path)).unwrap(),
        original
    );
    args["confirmDelete"] = json!(true);
    assert!(handler(&context, &args).await.is_err());
    let (control, _) = AgentTasks::default()
        .register("main", "root", "run", "session")
        .unwrap();
    let context = tools::ToolContext {
        control: Some(&control),
        ..context
    };
    let work = async {
        let result = handler(&context, &args).await;
        control.complete(result.as_ref().err());
        result.unwrap();
    };
    let ui = async {
        let pending = wait_card_preview(&control).await;
        assert_eq!(pending.operation_id, operation);
        assert_eq!(pending.titles, ["R"]);
        assert_eq!((pending.count, pending.total_changes), (1, 2));
        assert_eq!(
            std::fs::read_to_string(root.path().join(path)).unwrap(),
            original
        );
        control.resolve_card_confirmation(&operation, true).unwrap();
        acknowledge_card_write(&control, &operation).await;
    };
    tokio::time::timeout(Duration::from_secs(3), async { tokio::join!(work, ui) })
        .await
        .unwrap();
    let written = std::fs::read_to_string(root.path().join(path)).unwrap();
    let doc = crate::card_deck::parse(&written).unwrap();
    assert_eq!(doc.cards[0].id, "a");
    assert_eq!(doc.cards[0].front, "New");
    assert_eq!(doc.cards[1].back, "B");
    assert!(doc.cards[1].trashed);
}

#[tokio::test]
/// 创建单词组：后端生成页 id、真实写盘，并把内容交给同步端口物化卡片。
async fn create_word_group_writes_document_and_syncs() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let cards = FakeCards::default();
    let word_groups = FakeWordGroups::with_existing(None);
    let operation = uuid::Uuid::now_v7().to_string();
    let context = word_group_context(&files, &cards, &word_groups, &operation);
    let registered = tools::registry();
    let create = registered
        .iter()
        .find(|tool| tool.spec.name == "create_word_group")
        .expect("create_word_group 必须注册");
    assert!(create.spec.writes());
    assert!(create.async_handler.is_some());
    assert_eq!(create.spec.schema["required"], json!(["path", "words"]));

    let args = json!({
        "path": "英语/词汇.qword",
        "words": [
            {"word": "ephemeral", "phonetic": "/ɪˈfemərəl/", "meaning": "短暂的"},
            {"word": "frugal", "meaning": "节俭的"}
        ]
    });
    let outcome = (create.async_handler.unwrap())(&context, &args)
        .await
        .expect("创建成功");
    assert_eq!(outcome.value["pages"], 2);
    assert_eq!(outcome.value["cards"], 2);

    // 真实落盘：目录按路径创建，文档可被领域解析且 id 非空。
    let written = std::fs::read_to_string(root.path().join("英语/词汇.qword")).unwrap();
    let document = crate::word_group::parse(&written).unwrap();
    assert_eq!(document.words.len(), 2);
    assert!(document.words.iter().all(|page| !page.id.is_empty()));
    assert_eq!(document.words[0].meaning, "短暂的");

    // 同步端口拿到同一份内容，用户可见的改动块也留下了。
    let synced = word_groups.synced.lock().unwrap().clone();
    assert_eq!(synced.len(), 1);
    assert_eq!(synced[0], written);
    let message = outcome.message.expect("写入必须留下可见改动块");
    assert_eq!(message.kind, "change");
    assert_eq!(message.data["pages"], 2);
}

#[tokio::test]
/// 同名文件已存在时创建失败：不覆盖用户已有单词组。
async fn create_word_group_rejects_existing_file() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let cards = FakeCards::default();
    let word_groups = FakeWordGroups::with_existing(Some("{}"));
    let operation = uuid::Uuid::now_v7().to_string();
    let context = word_group_context(&files, &cards, &word_groups, &operation);
    let create = tools::registry()
        .into_iter()
        .find(|tool| tool.spec.name == "create_word_group")
        .unwrap();
    let args = json!({"path":"词汇.qword","words":[{"word":"ephemeral","meaning":"短暂的"}]});
    let error = (create.async_handler.unwrap())(&context, &args)
        .await
        .err()
        .expect("必须冲突");
    assert_eq!(error.code, "AGENT_NOTE_CONFLICT");
    assert!(!root.path().join("词汇.qword").exists());
}

#[tokio::test]
/// 更新单词组：必须提交 hash，按单词沿用旧 id，未出现的页默认保留。
async fn update_word_group_requires_hash_and_keeps_page_ids() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let cards = FakeCards::default();
    let word_groups = FakeWordGroups::for_root(root.path());
    let create_operation = uuid::Uuid::now_v7().to_string();
    let create = tools::registry()
        .into_iter()
        .find(|tool| tool.spec.name == "create_word_group")
        .unwrap();
    let created = json!({
        "path": "词汇.qword",
        "words": [
            {"word": "ephemeral", "meaning": "短暂的"},
            {"word": "frugal", "meaning": "节俭的"}
        ]
    });
    (create.async_handler.unwrap())(
        &word_group_context(&files, &cards, &word_groups, &create_operation),
        &created,
    )
    .await
    .unwrap();
    let hash = files.read("词汇.qword").unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_string();
    let before =
        crate::word_group::parse(&std::fs::read_to_string(root.path().join("词汇.qword")).unwrap())
            .unwrap();
    let ephemeral_id = before.words[0].id.clone();

    let update = tools::registry()
        .into_iter()
        .find(|tool| tool.spec.name == "update_word_group")
        .unwrap();
    let update_operation = uuid::Uuid::now_v7().to_string();
    let context = word_group_context(&files, &cards, &word_groups, &update_operation);
    // 缺 hash：直接拒绝，避免覆盖并发修改。
    let missing = json!({"path":"词汇.qword","words":[{"word":"ephemeral","meaning":"短暂的"}]});
    assert_eq!(
        (update.async_handler.unwrap())(&context, &missing)
            .await
            .err()
            .unwrap()
            .code,
        "VALIDATION_ERROR"
    );
    // 留下其中一页：ephemeral 沿用旧 id，frugal 保持原样。
    let args = json!({
        "path": "词汇.qword",
        "expectedHash": hash,
        "words": [{"word": "Ephemeral", "meaning": "短暂的（新）"}]
    });
    let outcome = (update.async_handler.unwrap())(&context, &args)
        .await
        .expect("更新成功");
    assert_eq!(outcome.value["pages"], 2);
    let after =
        crate::word_group::parse(&std::fs::read_to_string(root.path().join("词汇.qword")).unwrap())
            .unwrap();
    assert_eq!(after.words.len(), 2);
    assert_eq!(after.words[1], before.words[1]);
    assert_eq!(after.words[0].id, ephemeral_id);
    assert_eq!(after.words[0].meaning, "短暂的（新）");
}

#[tokio::test]
/// 路径与内容守住边界：.md 不能用单词组工具，单词组也不能用 edit_note。
async fn word_group_tools_enforce_path_and_field_rules() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let cards = FakeCards::default();
    let word_groups = FakeWordGroups::with_existing(None);
    let operation = uuid::Uuid::now_v7().to_string();
    let context = word_group_context(&files, &cards, &word_groups, &operation);
    let registry = tools::registry();
    let create = registry
        .iter()
        .find(|tool| tool.spec.name == "create_word_group")
        .unwrap();
    let md_path = json!({"path":"词汇.md","words":[{"word":"ephemeral","meaning":"短暂的"}]});
    assert_eq!(
        (create.async_handler.unwrap())(&context, &md_path)
            .await
            .err()
            .unwrap()
            .code,
        "WORD_GROUP_PATH_INVALID"
    );
    let unknown =
        json!({"path":"词汇.qword","words":[{"word":"ephemeral","meaning":"短暂的","id":"hack"}]});
    assert_eq!(
        (create.async_handler.unwrap())(&context, &unknown)
            .await
            .err()
            .unwrap()
            .code,
        "WORD_GROUP_INVALID"
    );
    let no_word = json!({"path":"词汇.qword","words":[{"meaning":"短暂的"}]});
    assert_eq!(
        (create.async_handler.unwrap())(&context, &no_word)
            .await
            .err()
            .unwrap()
            .code,
        "WORD_GROUP_INVALID"
    );

    let edit = registry
        .iter()
        .find(|tool| tool.spec.name == "edit_note")
        .unwrap();
    let edit_args = json!({"path":"词汇.qword","content":"{}","expectedHash":"h"});
    assert_eq!(
        (edit.handler)(&context, &edit_args).err().unwrap().code,
        "WORD_GROUP_TOOL_REQUIRED"
    );
}
