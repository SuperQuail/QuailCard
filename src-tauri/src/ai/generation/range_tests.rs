use super::*;
use serde_json::json;

/// 纯领域输入不依赖存储或网络。
fn input(text: &str) -> GenerationInput {
    GenerationInput {
        type_id: "qa".into(),
        study_mode_id: "self-review".into(),
        note_title: "测试".into(),
        source_text: text.into(),
        images: vec![],
        requested_count: -1,
        context: None,
    }
}

/// 稳定 ID 关联单个连续行区间。
fn item(id: &str, line: usize) -> Value {
    json!({"itemId":id,"keyword":id,"sourceRange":{"startLine":line,"endLine":line},"imageRef":null})
}

/// 落卡只提供 ID 而不重复抄写来源。
fn card(id: &str) -> Value {
    json!({"schema_version":1,"type_id":"qa","itemId":id,"fields":{"front":id,"back":"答案","detail":""}})
}

/// 新工具严格要求关系，旧参数缺失时即使题面与原文一致也不能推断为直接摘录。
#[test]
fn emit_relation_survives_plan_and_defaults_only_when_missing() {
    let input = input("材料");
    let schema = tools::generation_tool(&input).unwrap().schema;
    assert_eq!(
        schema["properties"]["relation"]["enum"],
        json!(CardSource::RELATIONS)
    );
    assert!(schema["required"]
        .as_array()
        .unwrap()
        .contains(&json!("relation")));
    for prompt in [
        build_generation_prompt(&input).unwrap().0,
        generation_mode_prompt(&input).unwrap(),
    ] {
        assert!(prompt.contains("relation"));
        assert!(CardSource::RELATIONS
            .iter()
            .all(|value| prompt.contains(*value)));
    }
    for relation in [
        None,
        Some("direct"),
        Some("derived"),
        Some("extended"),
        Some("unknown"),
    ] {
        let mut session = GenerationSession::new(&input).unwrap();
        session
            .submit_plan(&input, json!({"items":[item("材料",1)]}))
            .unwrap();
        let mut args = card("材料");
        if let Some(value) = relation {
            args["relation"] = json!(value);
        }
        let (_, canonical) = session.prepare_emit(args).unwrap();
        session.accept(&input, canonical).unwrap();
        let draft = &session.preview_cards()[0];
        assert_eq!(
            draft.source.as_ref().unwrap().relation.as_deref(),
            Some(relation.unwrap_or("unknown"))
        );
        assert!(!draft.fields.contains_key("relation"));
    }
}

/// 关闭附加来源也校验关系，错误不能消耗计划项，修复后不留下锚点。
#[test]
fn invalid_relation_can_be_retried_without_attaching_source() {
    let mut input = input("材料");
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .configure(&mut input, &json!({"options":{"attachSource":false}}))
        .unwrap();
    session
        .submit_plan(&input, json!({"items":[item("a",1)]}))
        .unwrap();
    let mut args = card("a");
    for invalid in [
        json!(null),
        json!(false),
        json!(""),
        json!("Direct"),
        json!("derived "),
    ] {
        args["relation"] = invalid;
        assert_eq!(
            session.accept(&input, args.clone()).unwrap_err().code,
            "INVALID_RELATION"
        );
    }
    args["relation"] = json!("derived");
    session.accept(&input, args).unwrap();
    let draft = &session.preview_cards()[0];
    assert!(draft.source.is_none());
    assert!(!draft.fields.contains_key("source"));
    assert!(!draft.fields.contains_key("relation"));
}

/// 开启保留原题时，只有后端确实还原的题面才能覆盖模型原先的关系。
#[test]
fn restored_question_uses_final_relation() {
    let mut input = input("问题：多少？答案：一\n普通陈述");
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .configure(
            &mut input,
            &json!({"options":{"preserveOriginalQuestions":true}}),
        )
        .unwrap();
    session
        .submit_plan(&input, json!({"items":[item("a",1),item("b",2)]}))
        .unwrap();
    for id in ["a", "b"] {
        let mut args = card(id);
        args["relation"] = json!("derived");
        session.accept(&input, args).unwrap();
    }
    let cards = session.preview_cards();
    assert_eq!(cards[0].fields["front"], "问题：多少？");
    assert_eq!(
        cards[0].source.as_ref().unwrap().relation.as_deref(),
        Some("direct")
    );
    assert_eq!(
        cards[1].source.as_ref().unwrap().relation.as_deref(),
        Some("derived")
    );
}

/// 章节包含子标题；代码块内同名标题不参与匹配，重复摘录用选区计算全文 UTF-16 坐标。
#[test]
fn section_scopes_snapshot_and_mixed_cards_share_one_limit() {
    let text = "😀\n重复\n```\n## 标题\n```\n## 标题\n重复\n### 子项\n单词\n## 其他";
    let mut input = input(text);
    input.type_id = "mixed".into();
    let mut session = GenerationSession::new(&input).unwrap();
    let receipt = session.configure(&mut input, &json!({
        "section":"标题", "targetCount":2, "options":{"includeExamples":true,"includeAliases":false},
        "instructions":"重点考查术语"
    })).unwrap();
    assert_eq!(receipt["request"]["instructions"], "重点考查术语");
    assert_eq!(input.source_text, "## 标题\n重复\n### 子项\n单词");
    assert!(generation_mode_prompt(&input)
        .unwrap()
        .contains("最多 2 张"));
    let tools = generation_tools(&input).unwrap();
    assert!(tools.iter().any(|tool| tool.name == "lookup_words"));
    let summary = session
        .submit_plan(
            &input,
            json!({"items":[item("a",7),item("b",9),item("c",8)]}),
        )
        .unwrap();
    assert_eq!(summary.errors[0].code, "COUNT_LIMIT_REACHED");
    let mut cloze =
        json!({"schema_version":1,"type_id":"cloze","itemId":"a","fields":{"front":"普通句子"}});
    assert_eq!(
        session.accept(&input, cloze.clone()).unwrap_err().code,
        "INVALID_CLOZE"
    );
    cloze["fields"]["front"] = json!("{{c1::重复}}");
    session.accept(&input, cloze).unwrap();
    let mut word = json!({"schema_version":1,"type_id":"vocabulary","itemId":"b","fields":{"front":"词","back":"word","detail":"","aliases":"无效"}});
    assert!(session.accept(&input, word.clone()).is_err());
    word["fields"]["example"] = json!("A word.");
    session.accept(&input, word).unwrap();
    assert!(session.fixed_complete());
    assert!(session.pending_keywords().is_empty());
    let cards = session.preview_cards();
    assert_eq!(cards[1].fields["aliases"], "");
    assert_eq!(cards[0].kind.as_deref(), Some("cloze"));
    let anchor = cards[0].source.as_ref().unwrap();
    assert_eq!(
        anchor.from,
        text[..text.rfind("重复").unwrap()].encode_utf16().count()
    );
    assert!(crate::card_generation::validate_source(text, anchor));
}

#[test]
fn disjoint_scope_uses_absolute_lines_and_rejects_synthetic_excerpts() {
    let text = "😀\n# 甲\n## 子\n相同\n# 乙\n相同\n# 丙\n相同\n结束";
    let mut input = input(text);
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .configure(
            &mut input,
            &json!({
                "scope":{"headings":["丙","子","甲"],"endLine":8},"options":{"attachSource":true}
            }),
        )
        .unwrap();
    assert_eq!(session.line_numbers, [2, 3, 4, 7, 8]);
    assert!(session.resolve_legacy(&input, "相同\n# 丙").is_err());
    let plan = session
        .submit_plan(&input, json!({"items":[item("ok",8),item("gap",6)]}))
        .unwrap();
    assert_eq!(plan.errors[0].code, "INVALID_SOURCE_RANGE");
    session.accept(&input, card("ok")).unwrap();
    let anchor = session.preview_cards()[0].source.as_ref().unwrap();
    assert_eq!(
        anchor.from,
        text[..text.rfind("相同").unwrap()].encode_utf16().count()
    );
    assert!(crate::card_generation::validate_source(text, anchor));
}

#[test]
fn explicit_duplicate_policy_allows_distinct_questions_with_one_keyword() {
    for avoid in [true, false] {
        let mut input = input("同一来源");
        let mut session = GenerationSession::new(&input).unwrap();
        session
            .configure(
                &mut input,
                &json!({"mode":"supplement","options":{
                    "avoidDuplicates":avoid,"includeRubric":false,"preserveOriginalQuestions":false
                }}),
            )
            .unwrap();
        let mut second = item("乙", 1);
        second["keyword"] = json!("甲");
        let plan = session
            .submit_plan(&input, json!({"items":[item("甲",1),second]}))
            .unwrap();
        if avoid {
            assert_eq!(plan.errors[0].code, "DUPLICATE_PLAN_ITEM");
            continue;
        }
        assert!(plan.errors.is_empty());
        for id in ["甲", "乙"] {
            let mut draft = card(id);
            draft["fields"]["rubric"] = json!("应移除");
            session.accept(&input, draft).unwrap();
        }
        assert_eq!(session.generated(), 2);
        assert!(session
            .preview_cards()
            .iter()
            .all(|c| !c.fields.contains_key("rubric")));
    }
}

#[test]
fn registered_options_and_fifty_card_limit_match_execution() {
    let schema = GenerationSession::request_properties();
    assert_eq!(schema["targetCount"]["maximum"], 50);
    assert_eq!(
        schema["scope"]["properties"]["headings"]["items"]["type"],
        "string"
    );
    for key in [
        "avoidDuplicates",
        "preserveOriginalQuestions",
        "attachSource",
        "includeRubric",
    ] {
        assert_eq!(schema["options"]["properties"][key]["type"], "boolean");
    }
    let mut input = input("材料");
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .configure(&mut input, &json!({"targetCount":50}))
        .unwrap();
    for i in 1..=50 {
        let id = i.to_string();
        session
            .submit_plan(&input, json!({"items":[item(&id, 1)]}))
            .unwrap();
        session.accept(&input, card(&id)).unwrap();
    }
    assert!(session.fixed_complete());
    assert_eq!(
        session.accept(&input, card("51")).unwrap_err().code,
        "COUNT_LIMIT_REACHED"
    );
}

/// 无效范围或选项必须在进入模式之前失败，不回退到全文生成。
#[test]
fn rejects_ambiguous_scope_and_invalid_request() {
    for args in [
        json!({"section":"标题"}),
        json!({"section":"未知"}),
        json!({"startLine":0,"endLine":1}),
        json!({"startLine":2,"endLine":1}),
        json!({"startLine":1,"endLine":9}),
        json!({"endLine":1}),
        json!({"section":"标题","startLine":1,"endLine":2}),
        json!({"mode":"replace"}),
        json!({"targetCount":0}),
        json!({"targetCount":51}),
        json!({"scope":{"headings":[]}}),
        json!({"scope":{"headings":["标题"]}}),
        json!({"scope":{"headings":["未知"]}}),
        json!({"scope":{"startLine":2,"endLine":1}}),
        json!({"scope":{"endLine":4}}),
        json!({"scope":{"startLine":1},"section":"标题"}),
        json!({"options":{"avoidDuplicates":"false"}}),
        json!({"options":{"includeRubric":"true"}}),
        json!({"options":{"unlisted":true}}),
        json!({"instructions":"长".repeat(2001)}),
    ] {
        let mut input = input("# 标题\n内容\n# 标题");
        let mut session = GenerationSession::new(&input).unwrap();
        assert!(session.configure(&mut input, &args).is_err(), "{args}");
    }
}

#[test]
/// 重复代码必须定位指定出现位置，保留制表符、尾部空格和 Unicode 坐标。
fn repeated_indented_source_uses_exact_snapshot_range() {
    let input = input(
        "😀
	code  
	code  ",
    );
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .submit_plan(&input, json!({"items":[item("second",3)]}))
        .unwrap();
    session.accept(&input, card("second")).unwrap();
    assert!(session.pending_keywords().is_empty());
    let source = session.finish(None).cards.remove(0).source.unwrap();
    assert_eq!(source.excerpt, "	code  ");
    assert_eq!(
        source.from,
        "😀
	code  
"
        .encode_utf16()
        .count()
    );
}

#[test]
/// 有效兄弟保留，所有错误有稳定 ID，修复无需重发整表。
fn partial_plan_retains_siblings_and_repairs_failed_ids() {
    let input = input(
        "甲
乙
丙",
    );
    let mut session = GenerationSession::new(&input).unwrap();
    let summary = session
        .submit_plan(
            &input,
            json!({"items":[item("a",1),item("b",0),item("c",9)]}),
        )
        .unwrap();
    assert_eq!(
        summary
            .errors
            .iter()
            .map(|e| e.item_id.as_str())
            .collect::<Vec<_>>(),
        ["b", "c"]
    );
    assert_eq!(summary.planned, 3);
    assert!(summary.changed);
    session.accept(&input, card("a")).unwrap();
    assert_eq!(session.pending_keywords().len(), 2);
    assert_eq!(
        session.accept(&input, card("b")).unwrap_err().code,
        "INVALID_PLAN_ITEM"
    );
    let summary = session
        .submit_plan(&input, json!({"items":[item("b",2),item("c",3)]}))
        .unwrap();
    assert!(summary.errors.is_empty());
    assert_eq!(summary.emitted, 1);
    session.accept(&input, card("b")).unwrap();
    session.accept(&input, card("c")).unwrap();
    assert!(session.pending_keywords().is_empty());
}

#[test]
/// 已落地来源不能重写或删除，未落地错误允许显式删除。
fn emitted_entries_are_immutable() {
    let input = input(
        "甲
乙",
    );
    let mut session = GenerationSession::new(&input).unwrap();
    session
        .submit_plan(&input, json!({"items":[item("a",1),item("b",8)]}))
        .unwrap();
    session.accept(&input, card("a")).unwrap();
    let summary = session
        .submit_plan(
            &input,
            json!({"items":[item("a",2)],"removeItemIds":["a","b"]}),
        )
        .unwrap();
    assert_eq!(summary.errors.len(), 2);
    assert!(summary
        .errors
        .iter()
        .all(|e| e.code == "EMITTED_ITEM_IMMUTABLE"));
    assert!(session.pending_keywords().is_empty());
    assert_eq!(session.finish(None).cards[0].fields["source"], "甲");
}

#[test]
/// 超长范围在计划阶段报错，避免生成成功却无法采纳。
fn invalid_ranges_do_not_report_progress() {
    let input = input(&"a".repeat(4001));
    let mut session = GenerationSession::new(&input).unwrap();
    let summary = session
        .submit_plan(&input, json!({"items":[item("long",1)]}))
        .unwrap();
    assert!(!summary.changed);
    assert_eq!(summary.errors[0].code, "INVALID_SOURCE_RANGE");
    assert!(!summary.pending_items[0].valid);
}

#[test]
/// 后续调用的材料变化不能改变已固定的来源事实。
fn source_snapshot_is_immutable_and_preserves_crlf() {
    let mut input = input("甲\r\n\t乙  \r\n丙");
    let mut session = GenerationSession::new(&input).unwrap();
    input.source_text = "不同的新材料".into();
    session.submit_plan(&input,json!({"items":[{"itemId":"a","keyword":"a","sourceRange":{"startLine":1,"endLine":2}}]})).unwrap();
    session.accept(&input, card("a")).unwrap();
    assert_eq!(
        session.finish(None).cards[0].fields["source"],
        "甲\r\n\t乙  \r"
    );
}

#[test]
/// 图片 ID 与文件名均可精确匹配，不建立文本坐标。
fn explicit_image_refs_use_provided_images_only() {
    let mut input = input("材料");
    input.images.push(crate::models::GenerationImage {
        name: "图.png".into(),
        mime_type: "image/png".into(),
        data_base64: "eA==".into(),
    });
    let mut session = GenerationSession::new(&input).unwrap();
    let summary = session
        .submit_plan(
            &input,
            json!({"items":[
                {"itemId":"a","keyword":"a","imageRef":"image-1"},
                {"itemId":"b","keyword":"b","imageRef":"图.png"},
                {"itemId":"c","keyword":"c","imageRef":"missing"}
            ]}),
        )
        .unwrap();
    assert_eq!(summary.errors[0].item_id, "c");
    let mut image_card = card("a");
    image_card["relation"] = json!("direct");
    session.accept(&input, image_card).unwrap();
    session.accept(&input, card("b")).unwrap();
    assert!(session
        .finish(None)
        .cards
        .iter()
        .all(|c| c.source.is_none() && c.fields["source"] == "图.png"));
}

#[test]
/// 删除重加和修改来回切换不能伪造进展。
fn remove_readd_and_oscillation_do_not_reset_progress() {
    let input = input(
        "甲
乙",
    );
    let mut session = GenerationSession::new(&input).unwrap();
    assert!(
        session
            .submit_plan(&input, json!({"items":[item("a",1)]}))
            .unwrap()
            .changed
    );
    assert!(
        !session
            .submit_plan(&input, json!({"removeItemIds":["a"],"items":[item("a",1)]}))
            .unwrap()
            .changed
    );
    assert!(
        !session
            .submit_plan(&input, json!({"items":[item("a",2)]}))
            .unwrap()
            .changed
    );
    assert!(
        !session
            .submit_plan(&input, json!({"items":[item("a",1)]}))
            .unwrap()
            .changed
    );
}

#[test]
/// 新的无 ID 坏项不能借用已修复占位的身份消失。
fn malformed_items_receive_collision_free_repair_ids() {
    let input = input("甲");
    let mut session = GenerationSession::new(&input).unwrap();
    let first = session.submit_plan(&input, json!({"items":[{}]})).unwrap();
    let id = first.errors[0].item_id.clone();
    session
        .submit_plan(&input, json!({"items":[item(&id,1)]}))
        .unwrap();
    session.accept(&input, card(&id)).unwrap();
    let next = session.submit_plan(&input, json!({"items":[{}]})).unwrap();
    assert_ne!(next.errors[0].item_id, id);
    assert_eq!(next.pending_items.len(), 1);
    assert!(!next.pending_items[0].valid);
}
