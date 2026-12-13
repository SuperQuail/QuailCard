use super::{checked, json, CardSource};

/// 查询可一次选齐七个分区，拼错摘录字段或传入字符串布尔值都应被拒绝。
#[test]
fn query_selectors_require_the_declared_names_and_types() {
    for name in ["list_cards", "get_cards", "search_cards"] {
        let mut args = json!({"path":"a.md","compact":true,"include":[
            "content","rubric","detail","source","sourceExcerpt","schedule","statistics"
        ]});
        if name == "search_cards" {
            args["query"] = json!("题");
        }
        checked(name, &args).unwrap();
        args["compact"] = json!("false");
        assert!(checked(name, &args).is_err());
        args["compact"] = json!(false);
        args["include"][4] = json!("excerpt");
        assert!(checked(name, &args).is_err());
    }
}

/// 新建卡片需要完整行范围。补标不能混入可能篡改原文的额外字段。
#[test]
fn relation_patch_is_distinct_from_range_selection() {
    let mut edit = json!({"path":"a.md","expectedRevision":1,"cardId":"c"});
    let mut create = json!({"path":"a.md","cards":[{"kind":"qa","front":"问","back":"答"}]});
    for relation in CardSource::RELATIONS {
        let mut source = json!({"relation":relation});
        edit["source"] = source.clone();
        checked("update_card", &edit).unwrap();
        create["cards"][0]["source"] = source.clone();
        assert!(checked("create_cards", &create).is_err());
        source["startLine"] = json!(1);
        source["endLine"] = json!(2);
        create["cards"][0]["source"] = source;
        checked("create_cards", &create).unwrap();
    }
    for source in [
        json!({"relation":null}),
        json!({"relation":"derived","excerpt":"替换"}),
        json!({"relation":"derived","startLine":1}),
        json!({"relation":"derived","heading":"章节"}),
        json!({"relation":"guess","startLine":1,"endLine":2}),
    ] {
        edit["source"] = source.clone();
        assert!(checked("update_card", &edit).is_err());
        let batch = json!({"path":"a.md","expectedRevision":1,"operations":[
            {"action":"update","cardId":"c","source":source}
        ]});
        assert!(checked("batch_edit_cards", &batch).is_err());
    }
}
