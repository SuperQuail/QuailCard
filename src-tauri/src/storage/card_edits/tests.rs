//! 使用真实临时知识库，不依赖网络或模型。重点检查重新打开后的卡片、原文和排期。
use super::*;
use crate::{
    models::{ReviewRating, SubmitReviewInput},
    storage::testutil::{self, TempDir},
};

mod relations;

/// 创建一篇具有真实行号、Unicode 和块锚点的材料。
async fn setup() -> (Storage, TempDir, TempDir) {
    let result = testutil::test_storage().await;
    std::fs::write(
        result.2.path().join("Java.md"),
        "# Java\n## JVM\n虚拟机 🐦 ^jvm\n## 类型\n整型",
    )
    .unwrap();
    std::fs::write(result.2.path().join("other.md"), "# 其他").unwrap();
    result
}

/// 通过公开的卡片管理端口构造测试集合。
fn seed(storage: &Storage, n: usize) -> Value {
    let cards: Vec<_> = (0..n).map(|i| json!({"kind":"qa","front":format!("问题 {i}"),"back":format!("答案 {i}"),"rubric":["要点"],"detail":"补充"})).collect();
    storage
        .card_tool(
            "create_cards",
            &json!({"path":"Java.md","cards":cards}),
            &[],
        )
        .unwrap();
    storage
        .card_tool(
            "list_cards",
            &json!({"path":"Java.md","detailLevel":"full","limit":200}),
            &[],
        )
        .unwrap()
}

/// 模拟真实复习，确认编辑和撤销都不会覆盖调度或重写当时的题面。
async fn review(storage: &Storage, id: &str) {
    storage
        .submit_review(SubmitReviewInput {
            card_id: id.into(),
            expected_version: 0,
            rating: ReviewRating::Again,
            idempotency_key: format!("answer-{id}"),
        })
        .await
        .unwrap();
}

#[tokio::test]
/// 原地精简 47 张到 36 张。变更前后比较磁盘字节和真实队列，不能只看操作回执。
async fn compress_in_place_preserves_answered_cards_and_undo_across_reload() {
    let (storage, config, vault) = setup().await;
    let initial = seed(&storage, 47);
    let cards = initial["items"].as_array().unwrap();
    let target = cards[0]["cardId"].as_str().unwrap();
    let untouched = cards[15]["cardId"].as_str().unwrap();
    for id in [target, untouched, cards[1]["id"].as_str().unwrap()] {
        review(&storage, id).await;
    }
    let mirror = vault.path().join(".quailcard/Java.json");
    let bytes = std::fs::read(&mirror).unwrap();
    let source_ids = cards[1..12]
        .iter()
        .map(|item| item["cardId"].clone())
        .collect::<Vec<_>>();
    let mut request = json!({"path":"Java.md","expectedRevision":initial["revision"],"dryRun":true,
        "operations":[{"action":"merge","targetCardId":target,"sourceCardIds":source_ids,"front":"JVM 的作用是什么？","back":"运行字节码"}]});
    let preview = storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    assert_eq!(preview["beforeCount"], 47);
    assert_eq!(preview["afterCount"], 36);
    assert_eq!(preview["changes"].as_array().unwrap().len(), 12);
    assert_eq!(std::fs::read(&mirror).unwrap(), bytes);
    assert!(!preview["applied"].as_bool().unwrap());
    assert_eq!(
        storage.get_review_queue(None, true).await.unwrap().len(),
        47
    );
    request["dryRun"] = json!(false);
    let applied = storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    assert_eq!(
        storage
            .card_tool("batch_edit_cards", &request, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    let db = Storage::open(config.path()).unwrap();
    db.open_vault(vault.path(), &[]).await.unwrap();
    let queue = db.get_review_queue(None, true).await.unwrap();
    assert_eq!(queue.len(), 36);
    assert!(queue
        .iter()
        .any(|c| c.id == target && c.front == "JVM 的作用是什么？" && c.version == 1));
    assert!(queue.iter().any(|c| c.id == untouched && c.version == 1));
    let archived = db
        .card_tool(
            "list_cards",
            &json!({"path":"Java.md","status":["archived"]}),
            &[],
        )
        .unwrap();
    assert_eq!(archived["total"], 11);
    let history = db
        .card_tool(
            "get_review_history",
            &json!({"paths":["Java.md"],"includeAnswers":true}),
            &[],
        )
        .unwrap();
    assert_eq!(history["total"], 3);
    assert!(history["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["question"] == "问题 0"));
    db.card_tool(
        "undo_card_edit",
        &json!({"path":"Java.md","undoId":applied["undoId"]}),
        &[],
    )
    .unwrap();
    assert_eq!(db.get_review_queue(None, true).await.unwrap().len(), 47);
    assert_eq!(db.get_review_progress(target).await.unwrap().lapses, 1);
    assert_eq!(
        db.list_note_cards("Java.md").await.unwrap()[0].front,
        "问题 0"
    );
}

#[tokio::test]
/// 批次中第二项无效时，之前所有暂存的变更都不应进入缓存或磁盘。
async fn invalid_batch_and_foreign_targets_leave_both_notes_intact() {
    let (storage, _config, vault) = setup().await;
    let original = seed(&storage, 2);
    let first = &original["items"][0]["id"];
    let mirror = vault.path().join(".quailcard/Java.json");
    let bytes = std::fs::read(&mirror).unwrap();
    let mut request = json!({"path":"Java.md","expectedRevision":original["revision"],"operations":[
        {"action":"update","cardId":first,"back":"新答案"},{"action":"suspend","cardId":"unknown"}]});
    assert!(storage
        .card_tool("batch_edit_cards", &request, &[])
        .is_err());
    request["operations"][1] = json!({"action":"move","cardId":first,"targetPath":"other.md"});
    assert_eq!(
        storage
            .card_tool("batch_edit_cards", &request, &["Java.md".to_string()])
            .unwrap_err()
            .code,
        "AGENT_SCOPE_DENIED"
    );
    assert_eq!(
        storage.list_note_cards("Java.md").await.unwrap()[0].back,
        "答案 0"
    );
    assert_eq!(std::fs::read(&mirror).unwrap(), bytes);
    assert!(storage
        .list_note_cards("other.md")
        .await
        .unwrap()
        .is_empty());
    let moved = storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    assert_eq!(
        storage.list_note_cards("other.md").await.unwrap()[0].back,
        "新答案"
    );
    let undo = json!({"path":"Java.md","undoId":moved["undoId"]});
    assert!(storage
        .card_tool("undo_card_edit", &undo, &["Java.md".to_owned()])
        .is_err());
    review(&storage, first.as_str().unwrap()).await;
    assert_eq!(
        storage
            .card_tool("undo_card_edit", &undo, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    assert_eq!(
        storage
            .get_review_progress(first.as_str().unwrap())
            .await
            .unwrap()
            .total_reviews,
        1
    );
}

#[tokio::test]
/// 单题版本、原文选区、全文搜索与显式删除授权均经过真实参数校验。
async fn full_read_search_and_recycle_preserve_identity() {
    let (storage, _config, _vault) = setup().await;
    let original = seed(&storage, 2);
    let first = &original["items"][0];
    let long = format!("{}HashMap", "字".repeat(400));
    let edit = json!({"path":"Java.md","cardId":first["id"],"expectedRevision":original["revision"],
        "back":long,"source":{"startLine":3,"endLine":3,"heading":"JVM","relation":"derived"}});
    storage.card_tool("update_card", &edit, &[]).unwrap();
    assert_eq!(
        storage
            .card_tool("update_card", &edit, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    let search =
        json!({"query":"hashmap","fields":["back"],"detailLevel":"full","includeStats":true});
    let page = storage
        .card_tool("search_cards", &search, &["Java.md".into()])
        .unwrap();
    let found = &page["items"][0];
    assert_eq!(found["back"], long);
    assert_eq!(found["cardId"], first["id"]);
    assert_eq!(found["rubric"], json!(["要点"]));
    assert_eq!(found["source"]["startLine"], 3);
    assert_eq!(
        storage
            .card_tool("search_cards", &search, &["other.md".into()])
            .unwrap()["total"],
        0
    );
    let mut delete = json!({"path":"Java.md","cardIds":[first["id"]]});
    assert_eq!(
        storage
            .card_tool("delete_card", &delete, &[])
            .unwrap_err()
            .code,
        "CARD_DELETE_CONFIRMATION_REQUIRED"
    );
    delete["confirmDelete"] = json!(true);
    delete["expectedRevision"] = first["revision"].clone();
    assert_eq!(
        storage
            .card_tool("delete_card", &delete, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    delete["expectedRevision"] = found["revision"].clone();
    storage.card_tool("delete_card", &delete, &[]).unwrap();
    delete.as_object_mut().unwrap().remove("expectedRevision");
    assert_eq!(
        storage.card_tool("search_cards", &search, &[]).unwrap()["total"],
        0
    );
    delete["mode"] = json!("restore");
    storage.card_tool("delete_card", &delete, &[]).unwrap();
    let restored = storage
        .card_tool("get_cards", &json!({"cardIds":[first["id"]]}), &[])
        .unwrap();
    assert_eq!(restored["items"][0]["back"], long);
}

#[tokio::test]
/// 移动后的原文仍归属于材料，目标的编辑器不画错选区，单篇授权也不能取得旧笔记摘录。
async fn moved_card_keeps_scoped_origin_after_reload() {
    let (storage, config, vault) = setup().await;
    let made = storage
        .card_tool(
            "create_cards",
            &json!({"path":"Java.md","cards":[{
                "kind":"qa","front":"问题","back":"回答","source":{"startLine":3,"endLine":3}
            }]}),
            &[],
        )
        .unwrap();
    let id = &made["changes"][0]["cardId"];
    let request = json!({"path":"Java.md","expectedRevision":made["revision"],
        "operations":[{"action":"move","cardId":id,"targetPath":"other.md"}]});
    storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    let db = Storage::open(config.path()).unwrap();
    db.open_vault(vault.path(), &[]).await.unwrap();
    let query = json!({"path":"other.md","cardIds":[id]});
    let restricted = db
        .card_tool("get_cards", &query, &["other.md".into()])
        .unwrap();
    assert!(restricted["items"][0]["source"].is_null());
    assert!(!restricted.to_string().contains("虚拟机"));
    let all = db.card_tool("get_cards", &query, &[]).unwrap();
    assert_eq!(all["items"][0]["source"]["path"], "Java.md");
    assert_eq!(all["items"][0]["source"]["blockId"], "jvm");
    let material = json!({"path":"Java.md"});
    assert_eq!(
        db.card_tool("get_card_sources", &material, &[]).unwrap()["linkedCount"],
        1
    );
    assert_eq!(
        db.card_tool("get_card_sources", &material, &["Java.md".into()])
            .unwrap()["linkedCount"],
        0
    );
    let home = json!({"path":"other.md","expectedRevision":all["revision"],
        "operations":[{"action":"move","cardId":id,"targetPath":"Java.md"}]});
    db.card_tool("batch_edit_cards", &home, &[]).unwrap();
    assert!(db.list_note_cards("Java.md").await.unwrap()[0]
        .source
        .is_some());
}

#[tokio::test]
/// 同一批行号在预览后发生偏移时，版本必须过期，不能把卡片绑定到别段正文。
async fn moved_source_requires_new_preview() {
    let (storage, _config, vault) = setup().await;
    let list = seed(&storage, 1);
    let mut request = json!({"path":"Java.md","dryRun":true,"expectedRevision":list["revision"],
        "operations":[{"action":"update","cardId":list["items"][0]["id"],"source":{"startLine":3,"endLine":3}}]});
    storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    std::fs::write(
        vault.path().join("Java.md"),
        "新行\n# Java\n## JVM\n虚拟机 🐦 ^jvm",
    )
    .unwrap();
    request["dryRun"] = json!(false);
    assert_eq!(
        storage
            .card_tool("batch_edit_cards", &request, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    assert!(storage.list_note_cards("Java.md").await.unwrap()[0]
        .source
        .is_none());
}

#[tokio::test]
/// 即使普通列表为空，回收站内已有历史也不能被文档撤销误删。
async fn hidden_cards_prevent_new_note_undo() {
    use crate::services::agent_ports::AgentRepository;
    let (storage, _config, vault) = setup().await;
    let files = crate::storage::agent::AgentFiles::new(vault.path()).unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    files.change(&id, "new.md", "笔记", None).unwrap();
    let result = storage
        .card_tool(
            "create_cards",
            &json!({"path":"new.md","cards":[{"kind":"qa","front":"问","back":"答"}]}),
            &[],
        )
        .unwrap();
    let card = &result["changes"][0]["cardId"];
    storage
        .card_tool(
            "set_card_status",
            &json!({"path":"new.md","cardIds":[card],"status":"archived"}),
            &[],
        )
        .unwrap();
    assert!(storage.undo_agent_document(&files, &id).is_err());
    assert!(vault.path().join("new.md").exists());
}

#[tokio::test]
/// 页面由完整题改成未完成草稿后，移动其上一次物化的卡片不能删除当前手稿。
async fn moving_previous_card_cannot_remove_a_draft() {
    let (storage, _config, vault) = setup().await;
    let path = "面试.qdeck";
    let file = vault.path().join(path);
    for back in ["旧答案", ""] {
        let doc =
            json!({"cards":[{"id":"draft","kind":"qa","front":"草稿","back":back}]}).to_string();
        std::fs::write(&file, &doc).unwrap();
        storage
            .rescan_vault(vault.path(), &[(path.into(), doc, 1)])
            .await
            .unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let list = storage
        .card_tool("list_cards", &json!({"path":path}), &[])
        .unwrap();
    assert_eq!(list["total"], 1);
    let request = json!({"path":path,"expectedRevision":list["revision"],
        "operations":[{"action":"move","cardId":"draft","targetPath":"other.md"}]});
    assert!(storage
        .card_tool("batch_edit_cards", &request, &[])
        .is_err());
    assert_eq!(std::fs::read(file).unwrap(), before);
    assert!(storage
        .list_note_cards("other.md")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
/// 独立卡组按页写回，重扫后不能丢草稿、原题身份、暂停状态或历史。
async fn split_deck_persists_through_reconciliation() {
    let (storage, _config, vault) = setup().await;
    let disk = vault.path().join("面试.qdeck");
    let doc = json!({"formatVersion":1,"cards":[{"id":"first","kind":"qa","front":"旧问","back":"旧答"},{"id":"draft","kind":"qa","front":"草稿"}]}).to_string();
    std::fs::write(&disk, &doc).unwrap();
    storage
        .rescan_vault(vault.path(), &[("面试.qdeck".into(), doc.clone(), 0)])
        .await
        .unwrap();
    review(&storage, "first").await;
    let list = storage
        .card_tool("list_cards", &json!({"path":"面试.qdeck"}), &[])
        .unwrap();
    let split = json!({"path":"面试.qdeck","expectedRevision":list["revision"],"operations":[
        {"action":"split","cardId":"first","cards":[{"kind":"qa","front":"新问","back":"新答"},{"kind":"cloze","front":"{{c1::Java}}"}]},
        {"action":"suspend","cardId":"first"}]});
    let applied = storage.card_tool("batch_edit_cards", &split, &[]).unwrap();
    let text = std::fs::read_to_string(&disk).unwrap();
    let pages = crate::card_deck::parse(&text).unwrap().cards;
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[0].id, "first");
    assert_eq!(pages[1].front, "草稿");
    storage
        .rescan_vault(vault.path(), &[("面试.qdeck".into(), text, 1)])
        .await
        .unwrap();
    assert_eq!(storage.get_review_queue(None, true).await.unwrap().len(), 1);
    let reloaded = storage.list_note_cards("面试.qdeck").await.unwrap();
    assert_eq!(
        (&reloaded[0].front[..], reloaded[0].total_reviews),
        ("新问", 1)
    );
    storage
        .card_tool(
            "undo_card_edit",
            &json!({"path":"面试.qdeck","undoId":applied["undoId"]}),
            &[],
        )
        .unwrap();
    assert_eq!(std::fs::read_to_string(disk).unwrap(), doc);
    assert_eq!(
        storage.get_review_queue(None, true).await.unwrap()[0].id,
        "first"
    );
}
