use super::*;
use crate::storage::testutil;

/// 不传标题让旧接口把同一段原文同时写入来源标签和锚点，便于测量重复量。
fn create(storage: &Storage, count: usize) -> Value {
    let cards: Vec<_> = (0..count)
        .map(|i| {
            json!({
                "kind":"qa", "front":format!("缓存穿透 {i} {}尾题", "问".repeat(250)),
                "back":format!("{}尾答", "答".repeat(250)), "detail":"解析", "rubric":["采分点"],
                "source":{"startLine":2,"endLine":2}
            })
        })
        .collect();
    storage
        .card_tool("create_cards", &json!({"path":"a.md","cards":cards}), &[])
        .unwrap()
}

/// 只测完整接口返回值的 UTF-8 字节数，保留分页、版本和所有卡片的实际开销。
#[tokio::test]
async fn compact_47_cards_serialized_output() {
    let (storage, _config, vault) = testutil::test_storage().await;
    let excerpt = format!("片段起点{}片段终点", "同段长来源".repeat(500));
    std::fs::write(
        vault.path().join("a.md"),
        format!("# 材料\n{excerpt}\n后文"),
    )
    .unwrap();
    create(&storage, 47);
    let measure = |label: &str, mut args: Value, expected: usize| {
        args["path"] = json!("a.md");
        args["detailLevel"] = json!("full");
        args["limit"] = json!(47);
        let result = storage.card_tool("list_cards", &args, &[]).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 47);
        assert_eq!(result, storage.card_tool("get_cards", &args, &[]).unwrap());
        let wire = serde_json::to_string(&result).unwrap();
        let copies = wire.matches(excerpt.as_str()).count();
        println!("{label} bytes={} excerpt_count={copies}", wire.len());
        assert_eq!(copies, expected);
        assert_eq!(wire.matches("片段起点").count(), expected);
        wire.len()
    };
    let legacy = measure("legacy_full", json!({}), 94);
    let compact = measure("compact_full", json!({"compact":true}), 0);
    let audit = measure(
        "compact_content_rubric_detail",
        json!({"compact":true,"detailLevel":"full","include":["content","rubric","detail"]}),
        0,
    );
    assert!(audit < compact);
    let sections = ["content", "detail", "rubric", "schedule", "source"];
    let location = measure("include_source", json!({"include":sections}), 0);
    let with_excerpt = measure(
        "compact_excerpt",
        json!({"compact":true,
        "include":["content","detail","rubric","schedule","source","sourceExcerpt"]}),
        47,
    );
    assert!(compact < location && location < legacy);
    assert!(compact < with_excerpt && with_excerpt < legacy);
}

/// 对同一页逐字段比较，防止用裁剪题面、丢失命中证据或改变翻页结果换取精简。
#[tokio::test]
async fn compact_preserves_content_evidence_and_paging() {
    let (storage, _config, vault) = testutil::test_storage().await;
    std::fs::write(vault.path().join("a.md"), "# 材料\n样本原文").unwrap();
    create(&storage, 3);
    for name in ["list_cards", "get_cards", "search_cards"] {
        let mut args =
            json!({"path":"a.md","limit":1,"offset":1,"detailLevel":"full","includeStats":true});
        if name == "search_cards" {
            args["query"] = json!("缓存穿透");
            args["mode"] = json!("semantic");
        }
        let old = storage.card_tool(name, &args, &[]).unwrap();
        args["compact"] = json!(true);
        let new = storage.card_tool(name, &args, &[]).unwrap();
        assert_eq!(new["nextOffset"], 2);
        assert_eq!(new["total"], 3);
        for key in [
            "path",
            "revision",
            "offset",
            "limit",
            "hasMore",
            "truncated",
            "nextOffset",
            "total",
        ] {
            assert_eq!(new[key], old[key]);
        }
        let before = &old["items"][0];
        let item = &new["items"][0];
        for key in [
            "cardId",
            "path",
            "revision",
            "kind",
            "status",
            "position",
            "front",
            "back",
            "detail",
            "aliases",
            "example",
            "rubric",
            "schedule",
            "statistics",
        ] {
            assert_eq!(item.get(key).unwrap(), &before[key], "{name} {key}");
        }
        for key in [
            "id",
            "notePath",
            "rubricPoints",
            "schedulerPhase",
            "version",
            "totalReviews",
            "dueAt",
            "intervalDays",
            "sourceRef",
        ] {
            assert!(
                before.get(key).is_some() && item.get(key).is_none(),
                "{name} {key}"
            );
        }
        for key in [
            "version",
            "dueAt",
            "totalReviews",
            "schedulerPhase",
            "intervalDays",
        ] {
            assert_eq!(
                item["schedule"].get(key).unwrap(),
                &before[key],
                "{name} {key}"
            );
        }
        assert_eq!(item["source"]["startLine"], 2);
        assert!(!new.to_string().contains("样本原文"));
        if name == "search_cards" {
            assert_eq!(item["matchEvidence"]["field"], "front");
            assert_eq!(item["matchEvidence"], before["matchEvidence"]);
        }
        args["detailLevel"] = json!("summary");
        let summary = storage.card_tool(name, &args, &[]).unwrap();
        args["compact"] = json!(false);
        let legacy_summary = storage.card_tool(name, &args, &[]).unwrap();
        for key in ["front", "back"] {
            let abbreviated = &summary["items"][0][key];
            assert_eq!(abbreviated, &legacy_summary["items"][0][key]);
            assert_ne!(abbreviated, &before[key]);
            assert!(abbreviated.as_str().unwrap().ends_with('…'));
        }
        assert!(summary["items"][0].get("source").is_none());
    }
}

/// 即使显式选择了摘录，关闭来源也必须消除全部关联字段。
#[tokio::test]
async fn compact_source_switches_and_legacy_labels() {
    let (storage, _config, vault) = testutil::test_storage().await;
    std::fs::write(vault.path().join("a.md"), "# 材料\n独有原文\n尾文").unwrap();
    create(&storage, 1);
    let read = |mut args: Value| {
        args["path"] = json!("a.md");
        storage.card_tool("list_cards", &args, &[]).unwrap()["items"][0].clone()
    };
    let legacy = read(json!({"includeSource":true}));
    assert_eq!(legacy["sourceRef"], "独有原文");
    assert_eq!(legacy["source"]["excerpt"], "独有原文");
    for args in [
        json!({"compact":true,"includeSource":true}),
        json!({"include":["source"]}),
        json!({"compact":true,"include":["source"]}),
        json!({"include":["content"],"includeSource":true}),
    ] {
        let item = read(args);
        assert_eq!(
            item["source"],
            json!({"heading":"材料","startLine":2,"endLine":2,"stale":false,"relation":"unknown"})
        );
        assert!(!item.to_string().contains("独有原文"));
    }
    for compact in [true, false] {
        for include in [json!(["sourceExcerpt"]), json!(["source", "sourceExcerpt"])] {
            let mut args = json!({"compact":compact,"include":include});
            let item = read(args.clone());
            assert_eq!(item["source"]["excerpt"], "独有原文");
            if include == json!(["sourceExcerpt"]) {
                assert_eq!(item["source"], json!({"excerpt":"独有原文"}));
            } else {
                assert_eq!(item["source"]["startLine"], 2);
            }
            assert_eq!(item.to_string().matches("独有原文").count(), 1);
            assert!(item.get("front").is_none() && item.get("sourceRef").is_none());
            for key in ["prefix", "suffix", "path", "textHash", "noteId"] {
                assert!(item["source"].get(key).is_none());
            }
            args["includeSource"] = json!(false);
            let hidden = read(args);
            for key in ["source", "sourceRef", "linkStatus"] {
                assert!(hidden.get(key).is_none());
            }
        }
    }
    // 模拟早期只有标签、没有结构化锚点的存量记录。
    {
        let mut state = storage.inner.cards.state.write().unwrap();
        let card = &mut state.notes.get_mut("a.md").unwrap()[0];
        card.source = None;
        card.source_ref = "自由标签".into();
    }
    assert_eq!(read(json!({"detailLevel":"full"}))["sourceRef"], "自由标签");
    for args in [
        json!({"compact":true,"detailLevel":"full"}),
        json!({"include":["sourceExcerpt"]}),
    ] {
        let item = read(args);
        assert_eq!(item["linkStatus"], "unlinked");
        assert!(item["source"].is_null() && !item.to_string().contains("自由标签"));
    }
}

/// 移动后只授权目标文件时，不能从原始标签、当前文档或旧锚点恢复来源。
#[tokio::test]
async fn compact_moved_source_respects_scope() {
    let (storage, _config, vault) = testutil::test_storage().await;
    std::fs::write(vault.path().join("a.md"), "# 私有章节\n私有段落").unwrap();
    std::fs::write(vault.path().join("b.md"), "# 目标\n其他内容").unwrap();
    let made = create(&storage, 1);
    storage.card_tool("batch_edit_cards", &json!({"path":"a.md","expectedRevision":made["revision"],
        "operations":[{"action":"move","cardId":made["changes"][0]["cardId"],"targetPath":"b.md"}]}), &[]).unwrap();
    for section in ["source", "sourceExcerpt"] {
        let args = json!({"path":"b.md","compact":true,"include":[section]});
        let restricted = storage
            .card_tool("get_cards", &args, &["b.md".into()])
            .unwrap();
        assert_eq!(restricted["items"][0]["linkStatus"], "restricted");
        assert!(restricted["items"][0]["source"].is_null());
        assert!(!restricted.to_string().contains("私有"));
        assert!(!restricted.to_string().contains("a.md"));
        let allowed = storage.card_tool("get_cards", &args, &[]).unwrap();
        if section == "source" {
            assert_eq!(allowed["items"][0]["source"]["path"], "a.md");
        } else {
            assert_eq!(allowed["items"][0]["source"], json!({"excerpt":"私有段落"}));
        }
        assert_eq!(
            allowed.to_string().matches("私有段落").count(),
            usize::from(section == "sourceExcerpt")
        );
    }
}
