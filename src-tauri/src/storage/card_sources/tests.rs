use super::*;

const PATH: &str = "课程/摘录.md";

/// 用同一份原文构造卡片，避免测试绕开写入时的选区校验。
fn card(id: &str, text: &str, line: usize) -> CardRecord {
    CardRecord {
        id: id.into(),
        source: Some(build(PATH, text, &json!({"startLine":line,"endLine":line})).unwrap()),
        ..Default::default()
    }
}

/// 多行选区保留内部换行和空白，emoji 在编辑器偏移中占两个单元。
#[test]
fn builds_exact_utf16_anchor() {
    let text = "# 😀\r\n 甲\r\n乙😀\r\n^p1\r\n尾";
    let input = json!({
        "startLine":2,"endLine":3,"heading":"章节","blockId":"p1","relation":"derived"
    });
    let source = build(PATH, text, &input).unwrap();
    assert_eq!((source.from, source.to), (6, 13));
    assert_eq!(source.excerpt, " 甲\r\n乙😀");
    assert!(validate_source(text, &source));
    let meta = describe(PATH, text, &source);
    for key in ["startLine", "endLine", "heading", "blockId", "relation"] {
        assert_eq!(meta[key], input[key]);
    }
    assert_eq!(meta["path"], PATH);
    assert_eq!(meta["excerptHash"], note_content_hash(&source.excerpt));
    assert_eq!(meta["stale"], false);
    assert_eq!(meta["relocated"], false);
    assert_eq!(build(PATH, text, &meta).unwrap(), source);
}

/// 明确行范围允许重复文本，向内收缩上下文边界不能切断代理对。
#[test]
fn repeated_line_and_context_limits() {
    let text = format!("答\n😀{}\n答\n{}😀", "甲".repeat(46), "乙".repeat(46));
    let source = card("a", &text, 3).source.unwrap();
    assert_eq!(source.prefix.encode_utf16().count(), 47);
    assert_eq!(source.suffix.encode_utf16().count(), 47);
    assert_eq!(source.start_line, Some(3));
    assert!(validate_source(&text, &source));
}

/// 空白末行保留闭区间，旧选区的末尾换行不能让相邻标题获得覆盖。
#[test]
fn trailing_newline_respects_section_boundary() {
    let source = build(PATH, "甲\n", &json!({"startLine":1,"endLine":2})).unwrap();
    assert_eq!(source.end_line, Some(2));
    let meta = describe(PATH, "甲\n# 新章", &source);
    assert_eq!(meta["endLine"], 1);
}

/// 无效范围、伪造的原文和跨笔记来源必须阻止批量写入。
#[test]
fn rejects_invalid_sources() {
    for input in [
        json!({}),
        json!({"startLine":1}),
        json!({"startLine":0,"endLine":1}),
        json!({"startLine":2,"endLine":1}),
        json!({"startLine":1,"endLine":3}),
        json!({"startLine":2,"endLine":2}),
        json!({"startLine":1,"endLine":1,"from":1}),
        json!({"startLine":1,"endLine":1,"excerpt":"改写"}),
        json!({"startLine":1,"endLine":1,"path":"别处.md"}),
        json!({"startLine":1,"endLine":1,"relation":"invented"}),
        json!({"startLine":1,"endLine":1,"blockId":42}),
        json!({"startLine":1,"endLine":1,"excerptHash":"错误"}),
    ] {
        assert!(build(PATH, "😀\n ", &input).is_err(), "{input}");
    }
    let input = json!({"startLine":1,"endLine":1});
    assert!(build(PATH, &"😀".repeat(4000), &input).is_ok());
    assert!(build(PATH, &"😀".repeat(4001), &input).is_err());
}

/// 旧行内来源可只读重定位，不扩写为整行，也不改变持久化快照。
#[test]
fn relocates_legacy_selection() {
    let old: CardSource = serde_json::from_value(json!({
        "from":1,"to":3,"excerpt":"😀","prefix":"甲","suffix":"乙"
    }))
    .unwrap();
    let text = "# 新章节\n甲😀乙\n另一个😀";
    let meta = describe(PATH, text, &old);
    assert_eq!(meta["relocated"], true);
    assert_eq!(meta["startLine"], 2);
    assert_eq!(meta["heading"], "新章节");
    assert_eq!(meta["excerpt"], "😀");
    assert_eq!(meta["relation"], "unknown");
    assert_eq!(old.relation, None);
    assert!(validate_source(
        text,
        &serde_json::from_value(meta).unwrap()
    ));
    assert_eq!(old.from, 1);
    assert_eq!(old.start_line, None);
}

/// 缺少判断依据时，新增、旧卡查询和统计都保留未判定状态，不能反向污染旧数据。
#[test]
fn valid_anchor_does_not_imply_direct_relation() {
    let fresh = card("fresh", "文本", 1);
    assert_eq!(
        fresh.source.as_ref().unwrap().relation.as_deref(),
        Some("unknown")
    );
    let mut legacy = card("legacy", "文本", 1);
    legacy.source.as_mut().unwrap().relation = None;
    let mut other = card("other", "文本", 1);
    other.source.as_mut().unwrap().relation = Some("future".into());
    let cards = [fresh, legacy, other];
    let result = report(PATH, "文本", &cards, &json!({})).unwrap();
    assert_eq!(
        result["relationCounts"],
        json!({"direct":0,"derived":0,"extended":0,"unknown":3})
    );
    assert!(result["sources"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["relation"] == "unknown"));
    assert!(cards[1].source.as_ref().unwrap().relation.is_none());
    assert_eq!(
        cards[2].source.as_ref().unwrap().relation.as_deref(),
        Some("future")
    );
}

/// 摘录变化、重叠多解及损坏的快照分别标记，不能拿第一处命中代替原文。
#[test]
fn distinguishes_stale_reasons() {
    let mut source = card("x", "aa", 1).source.unwrap();
    assert_eq!(describe(PATH, "bb", &source)["staleReason"], "missing");
    assert_eq!(describe(PATH, "xaaa", &source)["staleReason"], "ambiguous");
    let moved = describe(PATH, "😀\naa", &source);
    assert_eq!(moved["from"], 3);
    assert_eq!(moved["stale"], false);
    source.excerpt_hash = Some("bad".into());
    assert_eq!(describe(PATH, "aa", &source)["staleReason"], "invalid");
}

/// 章节覆盖按真实行范围计算，忽略 YAML、代码、过期来源和已移出列表的卡片。
#[test]
fn coverage_is_global_and_uses_resolved_lines() {
    let text = "---\n# YAML\n---\n# 父\n## 子\n甲\n## 子\n乙\n~~~\n# 代码\n~~~\n# 尾\n丙";
    let mut archived = card("archived", text, 8);
    archived.status = "archived".into();
    let mut trashed = card("trashed", text, 13);
    trashed.status = "trashed".into();
    let mut suspended = card("active2", "甲", 1);
    suspended.status = "suspended".into();
    let cards = [
        card("old", "已删", 1),
        suspended,
        archived,
        trashed,
        CardRecord::default(),
    ];
    let args = json!({"includeUncoveredSections":true,"includeStaleCards":true,"limit":1});
    let page = report(PATH, text, &cards, &args).unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["unlinkedCount"], 1);
    assert_eq!(page["nextOffset"], 1);
    assert_eq!(page["staleCards"][0]["cardId"], "old");
    assert_eq!(
        page["uncoveredSections"],
        json!([
            {"heading":"子","level":2,"startLine":7,"endLine":11},
            {"heading":"尾","level":1,"startLine":12,"endLine":13}
        ])
    );
    let mut next = args;
    next["offset"] = json!(1);
    next["includeExcerpt"] = json!(true);
    let second = report(PATH, text, &cards, &next).unwrap();
    assert_eq!(second["sources"][0]["excerpt"], "甲");
    assert_eq!(second["sources"][0]["startLine"], 6);
    assert_eq!(second["uncoveredSections"], page["uncoveredSections"]);
    assert_eq!(second["hasMore"], false);
}

#[test]
fn explicit_block_wins_and_stale_keeps_evidence() {
    let original = "原句\n\n^b-1";
    let source = card("a", original, 1).source.unwrap();
    assert_eq!(source.block_id.as_deref(), Some("b-1"));
    let moved = describe(PATH, "原句\n\n# 新章\n原句\n\n^b-1", &source);
    assert_eq!(moved["startLine"], 4);
    assert_eq!(moved["linkStatus"], "linked");
    assert_eq!(moved["sourceVersion"], note_content_hash(original));
    assert_eq!(moved["noteId"], PATH);
    assert_eq!(moved["noteIdKind"], "path");
    for (text, reason) in [
        ("原句\n\n改写\n^b-1", "changed"),
        ("原句", "missing"),
        ("原句\n\n^b-1\n副本 ^b-1", "ambiguous"),
    ] {
        let stale = describe(PATH, text, &source);
        assert_eq!(stale["linkStatus"], "stale");
        assert_eq!(stale["staleReason"], reason);
        assert_eq!(stale["excerpt"], "原句");
        assert_eq!(stale["textHash"], note_content_hash("原句"));
        assert_eq!(stale["sourceVersion"], note_content_hash(original));
        assert_eq!(stale["from"], 0);
    }
}

#[test]
fn rejects_invented_duplicate_and_non_markdown_markers() {
    let input = json!({"startLine":1,"endLine":1,"blockId":"id"});
    for text in [
        "普通文字",
        "正文 ^other",
        "正文 ^id\n另一处 ^id",
        "正文^id",
        "    代码 ^id",
    ] {
        assert!(build(PATH, text, &input).is_err());
    }
    let text = "---\nx: ^id\n---\n```\n代码 ^id\n```\n正文 ^id";
    assert_eq!(
        card("a", text, 7).source.unwrap().block_id.as_deref(),
        Some("id")
    );
    let legacy: CardSource = serde_json::from_value(json!({"excerpt":"正文","to":2})).unwrap();
    let meta = describe(PATH, text, &legacy);
    assert!(meta["sourceVersion"].is_null());
    assert!(meta["blockId"].is_null());
    assert_eq!(
        describe(PATH, "正文正文", &legacy)["staleReason"],
        "ambiguous"
    );
}

#[test]
fn counts_relations_and_sections_before_paging() {
    let text = "# 同名\n甲\n# 同名\n乙";
    let mut derived = card("b", text, 2);
    derived.source.as_mut().unwrap().relation = Some("derived".into());
    let mut direct = card("a", text, 2);
    direct.source.as_mut().unwrap().relation = Some("direct".into());
    let cards = [direct, derived, card("old", "丙", 1)];
    let page = report(
        PATH,
        text,
        &cards,
        &json!({"limit":1,"includeUncoveredSections":true}),
    )
    .unwrap();
    assert_eq!(page["linkedCount"], 2);
    assert_eq!(
        page["relationCounts"],
        json!({"direct":1,"derived":1,"extended":0,"unknown":0})
    );
    assert_eq!(page["sectionCounts"][0]["cardCount"], 2);
    assert_eq!(page["sectionCounts"][1]["cardCount"], 0);
    assert_eq!(page["coveredSectionCount"], 1);
    assert_eq!(page["uncoveredSectionCount"], 1);
}

/// 默认查询不泄露上下文或已删除摘录，参数错误必须显式返回。
#[test]
fn optional_fields_and_invalid_pagination() {
    let cards = [card("current", "正文", 1), card("old", "已删", 1)];
    let result = report(PATH, "正文", &cards, &json!({})).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["staleCount"], 1);
    assert!(result.get("staleCards").is_none());
    assert!(result.get("uncoveredSections").is_none());
    for key in ["excerpt", "prefix", "suffix"] {
        assert!(result["sources"][0].get(key).is_none());
    }
    for args in [
        json!({"offset":-1}),
        json!({"limit":0}),
        json!({"limit":201}),
        json!({"includeExcerpt":"yes"}),
    ] {
        assert!(report(PATH, "正文", &cards, &args).is_err());
    }
}
