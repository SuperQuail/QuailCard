/// 使用分页返回的身份改写，未授权删除必须在写盘前失败，同一 hash 可重试。
async fn verify_structured_updates(
    port: u16,
    token: &str,
    words: &Value,
    appended_words: &Value,
    deck: &Value,
    appended_deck: &Value,
) {
    let word_id = &words["words"][0]["cardId"];
    let card_id = &deck["cards"][0]["cardId"];
    assert!(word_id.is_string() && card_id.is_string());
    let args = json!({
        "path": words["path"], "expectedHash": appended_words["afterHash"],
        "words": [{"pageId": word_id, "word":"resilience", "meaning":"韧性"}],
        "missingCardPolicy":"archive"
    });
    let (err, result, _) = call_tool(port, token, "update_word_group", args).await;
    assert!(!err, "{result}");
    let (err, updated, _) = call_tool(
        port,
        token,
        "read_word_group",
        json!({"path":words["path"]}),
    )
    .await;
    assert!(!err);
    assert_eq!(&updated["words"][0]["cardId"], word_id);
    assert_eq!(updated["words"][0]["word"], "resilience");
    assert_eq!(updated["words"][1]["archived"], true);

    let mut args = json!({
        "path": deck["path"], "expectedHash": appended_deck["afterHash"],
        "cards": [{"cardId": card_id, "kind":"qa", "front":"CAS 的含义？", "back":"比较并交换"}],
        "missingCardPolicy":"delete"
    });
    assert!(
        call_tool(port, token, "update_card_deck", args.clone())
            .await
            .0
    );
    args["confirmDelete"] = json!(true);
    let (err, result, _) = call_tool(port, token, "update_card_deck", args).await;
    assert!(!err, "{result}");
    let (err, updated, _) =
        call_tool(port, token, "read_card_deck", json!({"path":deck["path"]})).await;
    assert!(!err);
    assert_eq!(&updated["cards"][0]["cardId"], card_id);
    assert_eq!(updated["cards"][0]["front"], "CAS 的含义？");
    assert_eq!(updated["cards"][1]["trashed"], true);
}

/// 通过真实 HTTP 工具验证回执，避免工具失败时空结果被误判为隐藏成功。
async fn page_tool(port: u16, token: &str, name: &str, args: Value) -> Value {
    let (err, result, _) = call_tool(port, token, name, args).await;
    assert!(!err, "{name}: {result}");
    result
}

#[tokio::test]
/// 两种文档都把末页移到首位，按原身份验证隐藏、撤销和再次重扫后的排期与历史。
async fn undo_missing_pages_preserves_status_and_reviews() {
    use crate::models::{ReviewRating, SubmitReviewInput};
    let config = TempDir::new();
    let vault = TempDir::new();
    let host = Arc::new(TestMcpHost::opened(config.path(), vault.path()).await);
    let server = McpServerHandle::new(config.path(), host.clone()).unwrap();
    let port = free_port().await;
    let settings = McpSettings {
        auto_start: true,
        port,
        require_auth: true,
    };
    assert!(server.on_vault_opened(&settings).await.running);
    let token = server.tokens.current().unwrap();
    let token = token.as_str();
    for (path, tool, key) in [
        ("词.qword", "word_group", "words"),
        ("题.qdeck", "card_deck", "cards"),
    ] {
        let entries: Vec<_> = ["one", "two", "three", "four"]
            .into_iter()
            .map(|text| {
                if key == "words" {
                    json!({"word":text,"meaning":"释义"})
                } else {
                    json!({"kind":"qa","front":text,"back":"答案"})
                }
            })
            .collect();
        page_tool(
            port,
            token,
            &format!("create_{tool}"),
            json!({"path":path,(key):entries}),
        )
        .await;
        let read = format!("read_{tool}");
        let doc = page_tool(port, token, &read, json!({"path":path})).await;
        let ids: Vec<_> = doc[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["cardId"].as_str().unwrap())
            .collect();
        let target = host.vault.agent_document_path(path).unwrap();
        let unmarked = std::fs::read(&target).unwrap();
        host.storage
            .submit_review(SubmitReviewInput {
                card_id: ids[1].into(),
                expected_version: 0,
                rating: ReviewRating::Again,
                idempotency_key: format!("before-{path}"),
            })
            .await
            .unwrap();
        let previous = json!({"paths":[path],"cardId":ids[1]});
        let prior_history = page_tool(port, token, "get_review_history", previous.clone()).await;
        assert_eq!(prior_history["total"], 1);
        for (i, status) in [(1, "suspended"), (2, "archived")] {
            page_tool(
                port,
                token,
                "set_card_status",
                json!({"path":path,"cardIds":[ids[i]],"status":status}),
            )
            .await;
        }
        let mut kept = entries[3].clone();
        kept["cardId"] = json!(ids[3]);
        let list = json!({"path":path,"detailLevel":"full","status":["active","suspended","archived","trashed"]});
        for (policy, hidden) in [("archive", "archived"), ("delete", "trashed")] {
            let before = page_tool(port, token, &read, json!({"path":path})).await;
            let args = json!({"path":path,"expectedHash":before["hash"],(key):[kept],
                "missingCardPolicy":policy,"confirmDelete":policy == "delete"});
            let change = page_tool(port, token, &format!("update_{tool}"), args).await;
            let current = page_tool(port, token, "list_cards", list.clone()).await;
            let rows = current["items"].as_array().unwrap();
            for id in &ids[..3] {
                assert_eq!(
                    rows.iter().find(|c| c["id"] == *id).unwrap()["status"],
                    hidden
                );
            }
            let retained = rows.iter().find(|c| c["id"] == ids[3]).unwrap();
            host.storage
                .submit_review(SubmitReviewInput {
                    card_id: ids[3].into(),
                    expected_version: retained["version"].as_i64().unwrap(),
                    rating: ReviewRating::Again,
                    idempotency_key: format!("review-{path}-{policy}"),
                })
                .await
                .unwrap();
            let history = json!({"paths":[path],"cardId":ids[3]});
            let learned = page_tool(port, token, "get_review_history", history.clone()).await;
            assert_eq!(learned["total"], if policy == "archive" { 1 } else { 2 });
            let undone = page_tool(
                port,
                token,
                "undo_change",
                json!({"changeId":change["changeId"]}),
            )
            .await;
            assert_eq!(undone["state"], "undone");
            host.storage
                .rescan_vault(
                    &host.vault.root().unwrap().unwrap(),
                    &host.vault.scan().unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                page_tool(port, token, &read, json!({"path":path})).await["hash"],
                before["hash"]
            );
            let restored = page_tool(port, token, "list_cards", list.clone()).await;
            for (i, status) in ["active", "suspended", "archived", "active"]
                .iter()
                .enumerate()
            {
                let card = &restored["items"][i];
                assert_eq!(card["id"], ids[i]);
                assert_eq!(card["status"], *status);
            }
            assert_eq!(restored["items"][3]["totalReviews"], learned["total"]);
            assert_eq!(
                page_tool(port, token, "get_review_history", history).await,
                learned
            );
            assert_eq!(
                page_tool(port, token, "get_review_history", previous.clone()).await,
                prior_history
            );
        }
        // 模拟旧编辑器写回没有隐藏字段的同一批页，普通重扫不能替用户取消归档。
        crate::storage::envelope::write_atomic(&target, &unmarked).unwrap();
        host.storage
            .rescan_vault(
                &host.vault.root().unwrap().unwrap(),
                &host.vault.scan().unwrap(),
            )
            .await
            .unwrap();
        let legacy = page_tool(port, token, "list_cards", list).await;
        assert_eq!(legacy["items"][1]["status"], "suspended");
        assert_eq!(legacy["items"][2]["status"], "archived");
    }
    server.stop().await;
}
