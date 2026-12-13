use super::{json, TempDir, TestMcpHost};
use crate::mcp::generation::GenerationStore;

/// 两页之间跨过未选章节，关闭来源后仍须通过范围校验，采纳不再回填来源。
#[tokio::test]
async fn disjoint_sections_preserve_question_and_adopt_without_source() {
    let config = TempDir::new();
    let vault = TempDir::new();
    let text = "😀\n# 甲\n内容\n# 乙\n未选\n# 丙\n选哪项？\nA. 一\nB. 二\n答案：二";
    std::fs::write(vault.path().join("note.md"), text).unwrap();
    let host = TestMcpHost::opened(config.path(), vault.path()).await;
    let store = GenerationStore::default();
    let started = store
        .start(
            &host,
            "note.md",
            "qa",
            &json!({
                "scope":{"headings":["丙","甲"],"startLine":3},"targetCount":50,
                "options":{"attachSource":false,"preserveOriginalQuestions":true,
                    "includeRubric":true,"avoidDuplicates":false}
            }),
        )
        .await
        .unwrap();
    let id = started["generationId"].as_str().unwrap();
    let page = store.read_material(id, None, Some(1)).await.unwrap();
    assert_eq!(page["lines"], json!([{"number":3,"text":"内容"}]));
    assert_eq!(page["nextOffset"], 2);
    let page = store.read_material(id, Some(2), None).await.unwrap();
    assert_eq!(page["lines"][0]["number"], 6);
    assert!(!page.to_string().contains("未选"));
    let plan = |start| {
        json!([{"itemId":"q","keyword":"选择",
        "sourceRange":{"startLine":start,"endLine":10},"imageRef":null}])
    };
    let invalid = store.plan_cards(id, plan(3), None).await.unwrap();
    assert_eq!(invalid["errors"][0]["code"], "INVALID_SOURCE_RANGE");
    assert_eq!(
        store.plan_cards(id, plan(7), None).await.unwrap()["ok"],
        true
    );
    let mut fields = json!({"front":"改写","back":"二","detail":""});
    assert!(store
        .emit_card(id, 1, "qa", "q", None, fields.clone())
        .await
        .is_err());
    fields["rubric"] = json!(["选二"]);
    store
        .emit_card(id, 1, "qa", "q", Some("direct"), fields)
        .await
        .unwrap();
    let result = store.finish(&host, id, "完成", true).await.unwrap();
    let draft = &result["cards"][0];
    assert_eq!(draft["fields"]["front"], "选哪项？\nA. 一\nB. 二");
    assert!(draft["source"].is_null());
    assert!(draft["fields"].get("source").is_none());
    let saved = host.storage.list_note_cards("note.md").await.unwrap();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].source.is_none() && saved[0].source_ref.is_empty());
    assert_eq!(saved[0].rubric_points, ["选二"]);
}

/// 省略保留开关时优先沿用原题，修复只选答案的计划后再采纳，并从实际题库回读。
#[tokio::test]
async fn default_question_list_adopts_the_interview_prompt_and_its_anchor() {
    let config = TempDir::new();
    let vault = TempDir::new();
    let text = "# 并发\n### 读多写少时选哪种锁？写入频繁时呢？\n比较两种锁的读写开销。\n### 如何避免饥饿？\n引入公平策略。";
    std::fs::write(vault.path().join("note.md"), text).unwrap();
    let host = TestMcpHost::opened(config.path(), vault.path()).await;
    let store = GenerationStore::default();
    let started = store
        .start(
            &host,
            "note.md",
            "qa",
            &json!({"targetCount":1,"options":{"includeRubric":false}}),
        )
        .await
        .unwrap();
    assert!(started["generation"]["guidance"]
        .as_str()
        .unwrap()
        .contains("一题一张"));
    let id = started["generationId"].as_str().unwrap();
    store.read_material(id, None, None).await.unwrap();
    let plan = |start| json!([{"itemId":"p","keyword":"比较锁","sourceRange":{"startLine":start,"endLine":3},"imageRef":null}]);
    let bad = store.plan_cards(id, plan(3), None).await.unwrap();
    assert_eq!(bad["errors"][0]["code"], "INCOMPLETE_QUESTION");
    assert_eq!(
        store.plan_cards(id, plan(2), None).await.unwrap()["ok"],
        true
    );
    store
        .emit_card(
            id,
            1,
            "qa",
            "p",
            Some("derived"),
            json!({"front":"什么是锁？","back":"比较读多写少和写入频繁时的成本。","detail":""}),
        )
        .await
        .unwrap();
    store.finish(&host, id, "已完成", true).await.unwrap();
    let saved = host.storage.list_note_cards("note.md").await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].front, "读多写少时选哪种锁？写入频繁时呢？");
    let source = saved[0].source.as_ref().unwrap();
    assert_eq!(source.relation.as_deref(), Some("direct"));
    assert!(crate::card_generation::validate_source(text, source));
}

/// 已有卡覆盖同一来源时，显式关闭去重允许采纳新的问法。
#[tokio::test]
async fn supplement_allows_new_question_on_covered_source_when_requested() {
    let config = TempDir::new();
    let vault = TempDir::new();
    std::fs::write(vault.path().join("note.md"), "水在标准大气压下沸点为 100°C").unwrap();
    let host = TestMcpHost::opened(config.path(), vault.path()).await;
    let store = GenerationStore::default();
    for (mode, avoid, front, back) in [
        ("append", true, "沸点是多少？", "100°C"),
        ("supplement", true, "气压条件是什么？", "标准大气压"),
        ("supplement", false, "气压条件是什么？", "标准大气压"),
    ] {
        let started = store
            .start(
                &host,
                "note.md",
                "qa",
                &json!({
                    "mode":mode,"options":{"avoidDuplicates":avoid,"includeRubric":false}
                }),
            )
            .await
            .unwrap();
        let id = started["generationId"].as_str().unwrap();
        let plan = store
            .plan_cards(
                id,
                json!([{
                    "itemId":"a","keyword":"沸点","sourceRange":{"startLine":1,"endLine":1}
                }]),
                None,
            )
            .await
            .unwrap();
        assert_eq!(plan["ok"], true);
        let emission = store
            .emit_card(
                id,
                1,
                "qa",
                "a",
                None,
                json!({
                    "front":front,"back":back,"detail":""
                }),
            )
            .await;
        if mode == "supplement" && avoid {
            assert_eq!(emission.unwrap_err().code, "SOURCE_COVERED");
            continue;
        }
        emission.unwrap();
        store.finish(&host, id, "完成", true).await.unwrap();
    }
    assert_eq!(
        host.storage.list_note_cards("note.md").await.unwrap().len(),
        2
    );
}

/// 五步协议使用固定选区的原文行号；重生成拒绝直接采纳且保留会话供用户查看。
#[tokio::test]
async fn scoped_mixed_generation_rejects_direct_regeneration_adoption() {
    let config = TempDir::new();
    let vault = TempDir::new();
    let note = vault.path().join("note.md");
    std::fs::write(&note, "😀\r\n概念\r\n末尾").unwrap();
    let host = TestMcpHost::opened(config.path(), vault.path()).await;
    let store = GenerationStore::default();
    let started = store
        .start(
            &host,
            "note.md",
            "mixed",
            &json!({
                "mode":"regenerate", "targetCount":1, "startLine":2, "endLine":2,
                "options":{"includeDetail":false}
            }),
        )
        .await
        .unwrap();
    let id = started["generationId"].as_str().unwrap();
    std::fs::write(&note, "已替换").unwrap();
    let material = store.read_material(id, None, None).await.unwrap();
    assert_eq!(material["totalLines"], 1);
    assert_eq!(material["lines"][0]["text"], "概念");
    let plan = store.plan_cards(id, json!([{
        "itemId":"one","keyword":"概念","sourceRange":{"startLine":2,"endLine":2},"imageRef":null
    }]), None).await.unwrap();
    assert_eq!(plan["ok"], true);
    let emitted = store
        .emit_card(
            id,
            1,
            "cloze",
            "one",
            Some("derived"),
            json!({"front":"{{c1::概念}}"}),
        )
        .await
        .unwrap();
    assert_eq!(emitted["remaining"], 0);
    assert!(store.finish(&host, id, "完成", true).await.is_err());
    let result = store.finish(&host, id, "查看", false).await.unwrap();
    assert_eq!(result["adopted"], false);
    assert_eq!(result["cards"][0]["kind"], "cloze");
    assert_eq!(result["cards"][0]["source"]["from"], 3);
    assert_eq!(result["cards"][0]["source"]["relation"], "derived");
    assert_eq!(result["preview"]["request"]["mode"], "regenerate");
    assert!(host
        .storage
        .list_note_cards("note.md")
        .await
        .unwrap()
        .is_empty());
}
