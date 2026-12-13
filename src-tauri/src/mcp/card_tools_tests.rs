//! 在同一临时知识库中检查卡片工具、生成、队列、学习统计与撤销的实际结果。
use super::{call_tool, json};

/// 使用生命周期测试已有的单词组、独立卡组与 Markdown 材料。
pub(super) async fn verify(port: u16, token: &str) {
    // 5. 直接 save_card（含省略 back 的 cloze 卡）+ get_card + 5 步锚点拆卡（验证 MCP 工具名与数组 rubric）
    let (err, saved_cloze, _) = call_tool(
        port,
        token,
        "save_card",
        json!({
            "notePath": "Rust/所有权.md",
            "kind": "cloze",
            "front": "Rust 每个值同时只有 {{c1::一个}} 所有者"
        }),
    )
    .await;
    assert!(!err, "save_card cloze without back failed: {saved_cloze}");
    let cloze_card_id = saved_cloze["id"].as_str().unwrap().to_string();
    let (err, full_card, _) = call_tool(
        port,
        token,
        "get_card",
        json!({"path": "Rust/所有权.md", "cardId": cloze_card_id}),
    )
    .await;
    assert!(!err);
    assert_eq!(full_card["kind"], "cloze");
    // 新增返回的版本只能用于同一张卡的一次内容变更。
    let mut edit = json!({"notePath":"Rust/所有权.md", "id":cloze_card_id,
        "kind":"cloze", "front":"所有权由 {{c1::编译器}} 检查"});
    assert!(call_tool(port, token, "save_card", edit.clone()).await.0);
    edit["expectedRevision"] = saved_cloze["revision"].clone();
    let (err, updated, _) = call_tool(port, token, "save_card", edit.clone()).await;
    assert!(!err, "{updated}");
    assert_eq!(updated["id"], saved_cloze["id"]);
    assert_ne!(updated["revision"], saved_cloze["revision"]);
    edit["front"] = saved_cloze["front"].clone();
    assert!(call_tool(port, token, "save_card", edit.clone()).await.0);
    edit["id"] = json!("unknown-card");
    assert!(call_tool(port, token, "save_card", edit).await.0);
    let (err, _, _) = call_tool(
        port,
        token,
        "delete_card",
        json!({"path": "Rust/所有权.md", "cardId": cloze_card_id, "confirmDelete":true}),
    )
    .await;
    assert!(!err);

    let (err, saved_card, _) = call_tool(
        port,
        token,
        "save_card",
        json!({
            "notePath": "Rust/所有权.md",
            "kind": "qa",
            "front": "Rust 值离开作用域会发生什么？",
            "back": "自动释放对应资源"
        }),
    )
    .await;
    assert!(!err);
    let saved_card_id = saved_card["id"].as_str().unwrap().to_string();

    let (err, started, _) = call_tool(
        port,
        token,
        "start_card_generation",
        json!({"path": "Rust/所有权.md", "kind": "qa"}),
    )
    .await;
    assert!(!err);
    let gen_id = started["generationId"].as_str().unwrap().to_string();
    let instruction = started["instruction"].as_str().unwrap();
    assert!(instruction.contains("finish_card_generation"));
    assert!(!instruction.contains("finish_generation"));

    let (err, mat, _) = call_tool(
        port,
        token,
        "read_generation_material",
        json!({"generationId": gen_id}),
    )
    .await;
    assert!(!err);
    assert!(mat["totalLines"].as_u64().unwrap() >= 3);

    let (err, planned, _) = call_tool(
        port,
        token,
        "plan_cards",
        json!({
            "generationId": gen_id,
            "items": [{
                "itemId": "own-1",
                "keyword": "唯一所有者",
                "sourceRange": {"startLine": 3, "endLine": 3},
                "imageRef": null
            }]
        }),
    )
    .await;
    assert!(!err);
    assert_eq!(planned["ok"], true);

    let mut emission = json!({
        "generationId": gen_id,
        "schema_version": 1,
        "type_id": "qa",
        "itemId": "own-1",
        "fields": {
            "front": "Rust 中每个值在同一时刻可以有几个所有者？",
            "back": "只能有一个所有者。",
            "detail": "所有权基础规则",
            "rubric": ["唯一所有者"]
        }
    });
    // 被拒绝的标注不能消耗计划项。改正后仍可用同一 itemId 出题并采纳。
    for invalid in [json!(null), json!(false), json!("guess")] {
        emission["relation"] = invalid;
        assert!(
            call_tool(port, token, "emit_card", emission.clone())
                .await
                .0
        );
    }
    emission["relation"] = json!("derived");
    let (err, emitted, _) = call_tool(port, token, "emit_card", emission).await;
    assert!(!err, "emit_card failed: {emitted}");
    assert_eq!(emitted["accepted"], true);

    let (err, finished, _) = call_tool(
        port,
        token,
        "finish_card_generation",
        json!({"generationId": gen_id, "reason": "全部考点已落地", "adopt": true}),
    )
    .await;
    assert!(!err);
    assert_eq!(finished["adopted"], true);
    assert_eq!(finished["cards"].as_array().unwrap().len(), 1);

    // 6. list_cards / delete_card / get_review_queue / get_study_dashboard
    let (err, listed, _) =
        call_tool(port, token, "list_cards", json!({"path": "Rust/所有权.md"})).await;
    assert!(!err);
    assert_eq!(listed["total"], 2);

    let (err, _, _) = call_tool(
        port,
        token,
        "delete_card",
        json!({"path": "Rust/所有权.md", "cardId": saved_card_id, "confirmDelete":true}),
    )
    .await;
    assert!(!err);

    let (err, queue, _) = call_tool(
        port,
        token,
        "get_review_queue",
        json!({"mode": "cram", "compact": true}),
    )
    .await;
    assert!(!err);
    // 词组与独立卡组各有一张可复习，Markdown 还剩一张已采纳的卡片。
    assert_eq!(queue["total"], 3);
    for (path, status) in [
        ("英语/核心词.qword", "archived"),
        ("面试/并发.qdeck", "trashed"),
    ] {
        let (err, hidden, _) = call_tool(
            port,
            token,
            "list_cards",
            json!({"path":path,"status":[status]}),
        )
        .await;
        assert!(!err);
        assert_eq!(hidden["total"], 1);
        assert!(!queue["cards"]
            .as_array()
            .unwrap()
            .iter()
            .any(|card| card["id"] == hidden["items"][0]["id"]));
    }
    let first = &queue["cards"][0];
    for order in ["default", "difficulty", "input"] {
        let (err, subset, _) = call_tool(
            port,
            token,
            "get_review_queue",
            json!({"mode":"cards", "paths":[first["notePath"]], "cardIds":[first["id"]],
                "order":order, "limit":1}),
        )
        .await;
        assert!(!err);
        assert_eq!(subset["total"], 1);
        assert_eq!(subset["cards"][0]["id"], first["id"]);
    }

    let (err, dash, _) = call_tool(
        port,
        token,
        "get_study_dashboard",
        json!({"includeHeatmap": false}),
    )
    .await;
    assert!(!err);
    assert_eq!(dash["totalCards"], 3);
    assert!(dash.get("heatmap").is_none());
    let path = "Rust/所有权.md";
    let (err, page, _) = call_tool(
        port,
        token,
        "list_cards",
        json!({"path":path,"detailLevel":"full"}),
    )
    .await;
    assert!(!err);
    assert_eq!(page["total"], 1);
    let card = &page["items"][0];
    assert_eq!(card["source"]["relation"], "derived");
    let (err, compact, _) = call_tool(
        port,
        token,
        "list_cards",
        json!({"path":path,"detailLevel":"full","compact":true,"include":["content","rubric","detail","source"]}),
    )
    .await;
    assert!(!err, "{compact}");
    let item = &compact["items"][0];
    assert_eq!(item["cardId"], card["id"]);
    assert_eq!(compact["revision"], page["revision"]);
    assert_eq!(item["source"]["startLine"], 3);
    assert_eq!(item["source"]["relation"], "derived");
    assert!(item.get("id").is_none() && item.get("sourceRef").is_none());
    assert!(item["source"].get("excerpt").is_none());
    let mut change = json!({"path":path,"expectedRevision":compact["revision"], "dryRun":true,
        "operations":[{"action":"update","cardId":item["cardId"],"front":"一份值能同时有几个所有者？","source":{"relation":"extended"}}]});
    let (err, preview, _) = call_tool(port, token, "batch_edit_cards", change.clone()).await;
    assert!(!err, "{preview}");
    assert_eq!(preview["applied"], false);
    assert_eq!(
        preview["changes"][0]["diff"]["front"]["before"],
        card["front"]
    );
    change["dryRun"] = json!(false);
    let (err, edited, _) = call_tool(port, token, "batch_edit_cards", change.clone()).await;
    assert!(!err, "{edited}");
    assert_eq!(edited["applied"], true);
    assert!(call_tool(port, token, "batch_edit_cards", change).await.0);
    let (err, hit, _) = call_tool(
        port,
        token,
        "search_cards",
        json!({"query":"一份值能","paths":[path],"fields":["front"],"compact":true,"include":["source","sourceExcerpt"]}),
    )
    .await;
    assert!(!err, "{hit}");
    let matched = &hit["items"][0];
    assert_eq!(matched["cardId"], card["id"]);
    assert_eq!(matched["source"]["relation"], "extended");
    assert_eq!(matched["source"]["excerpt"], card["source"]["excerpt"]);
    assert!(matched.get("sourceRef").is_none());
    let (err, undo, _) = call_tool(
        port,
        token,
        "undo_card_edit",
        json!({"path":path,"undoId":edited["undoId"]}),
    )
    .await;
    assert!(!err, "{undo}");
    assert_eq!(undo["revision"], page["revision"]);
    let (err, after, _) = call_tool(
        port,
        token,
        "get_cards",
        json!({"path":path,"cardIds":[card["id"]]}),
    )
    .await;
    assert!(!err);
    assert_eq!(after["items"][0]["front"], card["front"]);
    assert_eq!(after["items"][0]["source"], card["source"]);
    assert!(
        call_tool(
            port,
            token,
            "delete_card",
            json!({"path":path,"cardId":card["id"]})
        )
        .await
        .0
    );
}
