//! 关系补标必须保留手工选区，即使当前位置已由块标识重新定位。
use super::*;
use crate::models::{CardInput, CardSource};
use std::fs;

/// 通过编辑器保存含代理对的行内选区，自定义引用和短上下文能识别意外重建。
async fn inline_card(db: &Storage) -> String {
    let from = "# Java\n## JVM\n虚拟机 ".encode_utf16().count();
    db.save_card(CardInput {
        id: None,
        note_path: "Java.md".into(),
        kind: "qa".into(),
        front: "行内问题".into(),
        back: "行内回答".into(),
        detail: None,
        example: None,
        aliases: vec![],
        rubric: vec![],
        source_ref: Some("自定义引用".into()),
        source: Some(CardSource {
            from,
            to: from + 2,
            excerpt: "🐦".into(),
            prefix: "机 ".into(),
            suffix: " ^".into(),
            ..Default::default()
        }),
    })
    .await
    .unwrap()
    .id
}

/// 同时检查卡片文件和撤销目录，防止空提交留下可用的撤销记录。
fn snapshot(vault: &TempDir) -> (Vec<u8>, HashSet<std::ffi::OsString>) {
    let root = vault.path().join(".quailcard");
    let logs = fs::read_dir(root.join("agent/.card-edits"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    (fs::read(root.join("Java.json")).unwrap(), logs)
}

#[tokio::test]
/// 从整篇版本预览到重开撤销，验证原选区、调度、作答和关联统计全部可逆。
async fn batch_relabels_without_rebinding_or_rewriting_history() {
    let (db, config, vault) = setup().await;
    let first = inline_card(&db).await;
    let created = db
        .card_tool(
            "create_cards",
            &json!({"path":"Java.md","cards":[{
                "kind":"qa","front":"第二题","back":"原答案","source":{"startLine":5,"endLine":5,"relation":"direct"}
            }]}),
            &[],
        )
        .unwrap();
    let second = &created["changes"][0]["cardId"];
    review(&db, &first).await;
    let before = db.inner.cards.cards_of("Java.md");
    let anchor = before[0].source.as_ref().unwrap();
    assert_eq!(anchor.block_id.as_deref(), Some("jvm"));
    assert!(anchor.block_hash.is_some() && anchor.source_version.is_some());
    assert_eq!(before[0].history.len(), 1);
    let note = vault.path().join("Java.md");
    let text = format!("插行\n{}", fs::read_to_string(&note).unwrap());
    fs::write(&note, &text).unwrap();
    let disk = snapshot(&vault);
    let mut args = json!({"path":"Java.md","dryRun":true,"expectedRevision":created["revision"],"operations":[
        {"action":"update","cardId":first,"source":{"relation":"derived"}},
        {"action":"update","cardId":second,"back":"新答案","source":{"relation":"unknown"}}
    ]});
    assert_eq!(
        db.card_tool("batch_edit_cards", &args, &[])
            .unwrap_err()
            .code,
        "CARD_REVISION_CONFLICT"
    );
    let path = json!({"path":"Java.md"});
    args["expectedRevision"] = db.card_tool("list_cards", &path, &[]).unwrap()["revision"].clone();
    let preview = db.card_tool("batch_edit_cards", &args, &[]).unwrap();
    assert_eq!(preview["applied"], false);
    assert_eq!(
        preview["changes"][0]["diff"],
        json!({"source":{"before":{"relation":"unknown"},"after":{"relation":"derived"}}})
    );
    assert_eq!(preview["changes"][1]["diff"]["back"]["after"], "新答案");
    assert!(!preview.to_string().contains('🐦'));
    assert_eq!(snapshot(&vault), disk);
    assert_eq!(db.inner.cards.cards_of("Java.md"), before);
    args["dryRun"] = json!(false);
    let applied = db.card_tool("batch_edit_cards", &args, &[]).unwrap();
    assert_eq!(applied["applied"], true);
    assert_ne!(applied["revision"], args["expectedRevision"]);
    drop(db);
    let db = Storage::open(config.path()).unwrap();
    db.open_vault(vault.path(), &[]).await.unwrap();
    let actual = db.inner.cards.cards_of("Java.md");
    let mut expected = before.clone();
    expected[0].source.as_mut().unwrap().relation = Some("derived".into());
    expected[1].source.as_mut().unwrap().relation = Some("unknown".into());
    expected[1].back = "新答案".into();
    for (card, saved) in expected.iter_mut().zip(&actual) {
        card.updated_at = saved.updated_at;
    }
    assert_eq!(actual, expected);
    let report = db.card_tool("get_card_sources", &path, &[]).unwrap();
    assert_eq!(report["linkedCount"], 2);
    assert_eq!(
        report["relationCounts"],
        json!({"direct":0,"derived":1,"extended":0,"unknown":1})
    );
    db.card_tool(
        "undo_card_edit",
        &json!({"path":"Java.md","undoId":applied["undoId"]}),
        &[],
    )
    .unwrap();
    assert_eq!(db.inner.cards.cards_of("Java.md"), before);
    assert_eq!(
        db.card_tool("get_card_sources", &path, &[]).unwrap()["relationCounts"],
        json!({"direct":1,"derived":0,"extended":0,"unknown":1})
    );
    assert_eq!(fs::read_to_string(note).unwrap(), text);
}

/// 老文件只有行内选区，不能因为缺字段就重写整篇，也不能在预览或撤销时丢失未知状态。
#[tokio::test]
async fn legacy_inline_relation_roundtrip() {
    let (db, config, vault) = setup().await;
    let id = inline_card(&db).await;
    drop(db);
    let mirror = vault.path().join(".quailcard/Java.json");
    let mut file: Value = serde_json::from_slice(&fs::read(&mirror).unwrap()).unwrap();
    let source = file["cards"][0]["source"].as_object_mut().unwrap();
    source.retain(|key, _| {
        matches!(
            key.as_str(),
            "from" | "to" | "excerpt" | "prefix" | "suffix"
        )
    });
    let bytes = serde_json::to_vec(&file).unwrap();
    fs::write(&mirror, &bytes).unwrap();
    let db = Storage::open(config.path()).unwrap();
    db.open_vault(vault.path(), &[]).await.unwrap();
    let before = db.inner.cards.cards_of("Java.md");
    assert!(before[0].source.as_ref().unwrap().relation.is_none());
    let list = db
        .card_tool("get_cards", &json!({"path":"Java.md","compact":true}), &[])
        .unwrap();
    assert_eq!(list["items"][0]["source"]["relation"], "unknown");
    let mut args = json!({"path":"Java.md","expectedRevision":list["revision"],"operations":[
        {"action":"update","cardId":id,"source":{"relation":"unknown"}}
    ]});
    let unchanged = db.card_tool("batch_edit_cards", &args, &[]).unwrap();
    assert_eq!(unchanged["changed"], false);
    assert!(unchanged["undoId"].is_null());
    args["operations"][0]["source"]["relation"] = json!("derived");
    args["dryRun"] = json!(true);
    let preview = db.card_tool("batch_edit_cards", &args, &[]).unwrap();
    assert_eq!(
        preview["changes"][0]["diff"],
        json!({"source":{"before":{"relation":"unknown"},"after":{"relation":"derived"}}})
    );
    assert_eq!(fs::read(&mirror).unwrap(), bytes);
    args["dryRun"] = json!(false);
    let edit = db.card_tool("batch_edit_cards", &args, &[]).unwrap();
    let mut expected = before[0].source.clone().unwrap();
    expected.relation = Some("derived".into());
    assert_eq!(db.inner.cards.cards_of("Java.md")[0].source, Some(expected));
    db.card_tool(
        "undo_card_edit",
        &json!({"path":"Java.md","undoId":edit["undoId"]}),
        &[],
    )
    .unwrap();
    assert_eq!(db.inner.cards.cards_of("Java.md"), before);
}

#[tokio::test]
/// 单题内容版本不能代替整篇版本，补标后发生的复习也不能被撤销覆盖。
async fn single_update_requires_document_revision_and_guards_new_reviews() {
    let (db, _config, _vault) = setup().await;
    let id = inline_card(&db).await;
    let list = db
        .card_tool("list_cards", &json!({"path":"Java.md"}), &[])
        .unwrap();
    let mut args = json!({"path":"Java.md","cardId":id,"expectedRevision":list["items"][0]["revision"],"source":{"relation":"extended"}});
    assert_eq!(
        db.card_tool("update_card", &args, &[]).unwrap_err().code,
        "CARD_REVISION_CONFLICT"
    );
    args["expectedRevision"] = list["revision"].clone();
    let edit = db.card_tool("update_card", &args, &[]).unwrap();
    assert_eq!(
        db.card_tool("update_card", &args, &[]).unwrap_err().code,
        "CARD_REVISION_CONFLICT"
    );
    args["expectedRevision"] = edit["revision"].clone();
    args["front"] = json!("新题");
    args["source"]["relation"] = json!("direct");
    let edit = db.card_tool("update_card", &args, &[]).unwrap();
    review(&db, &id).await;
    let reviewed = db.inner.cards.cards_of("Java.md");
    assert_eq!(reviewed[0].front, "新题");
    assert_eq!(reviewed[0].history.len(), 1);
    assert_eq!(
        db.card_tool(
            "undo_card_edit",
            &json!({"path":"Java.md","undoId":edit["undoId"]}),
            &[]
        )
        .unwrap_err()
        .code,
        "CARD_REVISION_CONFLICT"
    );
    assert_eq!(db.inner.cards.cards_of("Java.md"), reviewed);
}

#[tokio::test]
/// 缺少完整行范围的混合输入不得误走补标分支，创建也不能凭关系生成来源。
async fn reject_partial_sources_and_relation_only_creation() {
    let (db, _config, _vault) = setup().await;
    let id = inline_card(&db).await;
    let before = db.inner.cards.cards_of("Java.md");
    let list = db
        .card_tool("list_cards", &json!({"path":"Java.md"}), &[])
        .unwrap();
    for source in [
        json!({}),
        json!({"relation":"fake"}),
        json!({"heading":"JVM"}),
        json!({"blockId":"jvm"}),
        json!({"startLine":3,"relation":"derived"}),
        json!({"endLine":3,"relation":"derived"}),
        json!({"heading":"JVM","relation":"derived"}),
        json!({"blockId":"jvm","relation":"derived"}),
    ] {
        let args = json!({"path":"Java.md","cardId":id,"expectedRevision":list["revision"],"source":source});
        assert!(db.card_tool("update_card", &args, &[]).is_err(), "{source}");
    }
    let create = json!({"path":"Java.md","cards":[{"kind":"qa","front":"问","back":"答","source":{"relation":"direct"}}]});
    assert!(db.card_tool("create_cards", &create, &[]).is_err());
    assert_eq!(db.inner.cards.cards_of("Java.md"), before);
}

#[tokio::test]
/// 只有更新动作能仅补标，移出材料后可显式重选本篇原文，不能用目标版本给原笔记补标。
async fn source_permissions_follow_action_and_origin() {
    let (db, _config, _vault) = setup().await;
    let id = inline_card(&db).await;
    let list = seed(&db, 1);
    let other = &list["items"][1]["id"];
    for path in ["Java.md", "other.md"] {
        let local = path == "Java.md";
        let scope = [path.to_owned()];
        let rev = db
            .card_tool("list_cards", &json!({"path":path}), &scope)
            .unwrap()["revision"]
            .clone();
        let before = db.inner.cards.cards_of(path);
        let source = json!({"relation":"extended"});
        let mut ops = vec![
            json!({"action":"merge","targetCardId":id,"sourceCardIds":[other],"front":"合","back":"答","source":source}),
            json!({"action":"split","cardId":id,"cards":[{"kind":"qa","front":"甲","back":"答","source":source},{"kind":"qa","front":"乙","back":"答"}]}),
        ];
        if !local {
            ops.push(json!({"action":"update","cardId":id,"source":source}));
        }
        for op in ops {
            let args = json!({"path":path,"expectedRevision":rev,"operations":[op]});
            assert!(
                db.card_tool("batch_edit_cards", &args, &scope).is_err(),
                "{op}"
            );
            assert_eq!(db.inner.cards.cards_of(path), before);
        }
        if local {
            let args = json!({"path":path,"expectedRevision":rev,"operations":[
                {"action":"move","cardId":id,"targetPath":"other.md"},
                {"action":"move","cardId":other,"targetPath":"other.md"}
            ]});
            db.card_tool("batch_edit_cards", &args, &[]).unwrap();
        } else {
            let args = json!({"path":path,"expectedRevision":rev,"cardId":id,"back":"保留来源"});
            db.card_tool("update_card", &args, &scope).unwrap();
            let after = db.inner.cards.cards_of(path);
            assert!(before[0].original_source.is_some());
            assert_eq!(after[0].original_source, before[0].original_source);
            let doc = db
                .card_tool("list_cards", &json!({"path":path}), &scope)
                .unwrap();
            let select = json!({"path":path,"expectedRevision":doc["revision"],"cardId":id,
                "source":{"startLine":1,"endLine":1,"relation":"direct"}});
            db.card_tool("update_card", &select, &scope).unwrap();
            let rebound = db.inner.cards.cards_of(path);
            assert!(rebound[0].original_source.is_none());
            assert_eq!(rebound[0].source.as_ref().unwrap().excerpt, "# 其他");
        }
    }
}

#[tokio::test]
/// 第二项无锚点或已过期时，第一项即使有效也不能落盘或发布到内存。
async fn invalid_second_relation_aborts_entire_batch() {
    let (db, _config, vault) = setup().await;
    let list = seed(&db, 2);
    let first = &list["items"][0]["id"];
    let missing = &list["items"][1]["id"];
    let stale = inline_card(&db).await;
    let bind = json!({"path":"Java.md","cardId":first,"expectedRevision":db.card_tool("list_cards", &json!({"path":"Java.md"}), &[]).unwrap()["revision"],"source":{"startLine":5,"endLine":5}});
    let mut preview = bind.clone();
    preview["dryRun"] = json!(true);
    assert_eq!(
        db.card_tool("update_card", &preview, &[]).unwrap()["changes"][0]["diff"]["source"]
            ["after"]["excerpt"],
        "整型"
    );
    db.card_tool("update_card", &bind, &[]).unwrap();
    fs::write(
        vault.path().join("Java.md"),
        "# Java\n## JVM\n已改写 ^jvm\n## 类型\n整型",
    )
    .unwrap();
    let current = db
        .card_tool("list_cards", &json!({"path":"Java.md"}), &[])
        .unwrap();
    let disk = snapshot(&vault);
    let before = db.inner.cards.cards_of("Java.md");
    let valid = json!({"action":"update","cardId":first,"source":{"relation":"derived"}});
    let check = json!({"path":"Java.md","expectedRevision":current["revision"],"operations":[valid],"dryRun":true});
    assert_eq!(
        db.card_tool("batch_edit_cards", &check, &[]).unwrap()["changed"],
        true
    );
    for id in [missing.clone(), json!(stale)] {
        let args = json!({"path":"Java.md","expectedRevision":current["revision"],"operations":[
            valid, {"action":"update","cardId":id,"source":{"relation":"extended"}}
        ]});
        assert!(db.card_tool("batch_edit_cards", &args, &[]).is_err());
        assert_eq!(db.inner.cards.cards_of("Java.md"), before);
        assert_eq!(snapshot(&vault), disk);
    }
}
