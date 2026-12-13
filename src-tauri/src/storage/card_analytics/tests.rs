use super::*;

/// 一条旧记录和一条带敏感内容的新记录，同卡现题与历史题故意不同。
fn sample(id: &str, status: &str) -> CardRecord {
    CardRecord {
        id: id.into(),
        status: status.into(),
        front: "新版".into(),
        back: "新答案".into(),
        history: vec![
            serde_json::from_value(json!({"result":"hard", "reviewedAt":57599})).unwrap(),
            HistoryRecord {
                reviewed_at: 57600,
                rated_at: Some(57601),
                duration_ms: Some(800),
                result: "again".into(),
                card_version: Some(7),
                question: Some("旧题".into()),
                user_answer: Some("私密回答".into()),
                reference_answer: Some("旧答案".into()),
                idempotency_key: "私密键".into(),
                ai_evaluation: Some(
                    json!({"hitPoints":["命中"],"missingPoints":["遗漏"],"feedback":"私密反馈"}),
                ),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

/// 构造同名不同目录与回收站记录，确保不会越权聚合。
fn fixture() -> (CardState, Vec<String>) {
    let mut state = CardState::default();
    state.notes.insert(
        "A/n.md".into(),
        vec![sample("a", "active"), sample("b", "trashed")],
    );
    state
        .notes
        .insert("B/n.md".into(), vec![sample("c", "archived")]);
    (state, vec!["A/n.md".into()])
}

#[test]
/// 两种查询都不能用 ID 扩大访问范围，重复授权也不能重复计数。
fn enforces_scope_and_status() {
    let (state, mut paths) = fixture();
    paths.push("A/n.md".into());
    assert!(statistics(&state.notes["A/n.md"][1]).is_null());
    for (name, total) in [("get_review_stats", 1), ("get_review_history", 2)] {
        assert_eq!(query(name, &json!({}), &[], &state).unwrap()["total"], 0);
        assert_eq!(
            query(name, &json!({}), &paths, &state).unwrap()["total"],
            total
        );
        for ids in [json!([]), json!(["b", "c"])] {
            assert_eq!(
                query(name, &json!({"cardIds":ids}), &paths, &state).unwrap()["total"],
                0
            );
        }
    }
}

#[test]
/// 回答需显式开启，任何情况下都不得返回内部键和自由文本反馈。
fn history_is_private_and_versioned() {
    let (state, paths) = fixture();
    let read = |args| query("get_review_history", &args, &paths, &state).unwrap();
    let first = read(json!({"limit":1}));
    assert_eq!(first["nextOffset"], 1);
    assert_eq!(first["items"][0]["durationMs"], 800);
    for text in ["私密", "旧题", "旧答案", "命中", "遗漏", "新版"] {
        assert!(!first.to_string().contains(text));
    }
    let full = read(json!({"cardId":"a", "includeAnswers":true}));
    let row = &full["items"][0];
    assert_eq!(row["question"], "旧题");
    assert_eq!(row["cardVersion"], 7);
    assert_eq!(row["userAnswer"], "私密回答");
    assert_eq!(row["referenceAnswer"], "旧答案");
    assert_eq!(row["hitPoints"], json!(["命中"]));
    assert_eq!(row["missingPoints"], json!(["遗漏"]));
    assert!(!full.to_string().contains("私密反馈"));
    assert!(!full.to_string().contains("私密键"));
    let legacy = read(json!({"offset":1, "includeAnswers":true}));
    for key in [
        "question",
        "userAnswer",
        "referenceAnswer",
        "durationMs",
        "cardVersion",
        "hitPoints",
        "ratedAt",
    ] {
        assert!(legacy["items"][0][key].is_null());
    }
}

#[test]
/// UTC+8 日界两侧相差一秒，按日统计和时间过滤必须一致。
fn local_days_and_weighting() {
    let (state, mut paths) = fixture();
    paths.push("B/n.md".into());
    let read = |args| query("get_review_stats", &args, &paths, &state).unwrap();
    let days = read(json!({"groupBy":"day", "tzOffsetMinutes":480}));
    assert_eq!(days["total"], 2);
    assert_eq!(days["items"][0]["day"], "1970-01-02");
    assert_eq!(days["items"][0]["lapses"], 2);
    assert!(days["items"][1]["averageDuration"].is_null());
    let opts = Options {
        days: Some(1),
        tz_offset_minutes: 480,
        ..Default::default()
    };
    let card = &state.notes["A/n.md"][0];
    assert!(!opts.contains(&card.history[0], 57600));
    assert!(opts.contains(&card.history[1], 57600));
    for group in ["note", "folder", "card"] {
        let page = read(json!({"groupBy":group, "limit":1}));
        assert_eq!(page["total"], 2);
        let row = &page["items"][0];
        assert_eq!(row["averageDuration"], 800.0);
        assert_eq!(row["retention"], 0.5);
        assert_eq!(row["reviewCount"], 2);
        assert_eq!(
            row["ratingDistribution"],
            json!({"again":1,"hard":1,"good":0})
        );
    }
}

#[test]
/// 调度读数与调度器一致，排序先于分页。
fn scheduler_and_sort() {
    let (mut state, paths) = fixture();
    let mut card = sample("z", "suspended");
    card.history[0].result = "again".into();
    card.review.difficulty = 9.0;
    card.review.last_review_at = Some(0);
    card.review.stability = Some(1.0);
    assert_eq!(stats::single(&card, 86400)["retrievability"], 0.9);
    assert!(statistics(&card)["nextReview"].is_null());
    state.notes.get_mut("A/n.md").unwrap().push(card);
    for sort in ["difficulty", "lapses", "retention"] {
        let page = query(
            "get_review_stats",
            &json!({"limit":1, "sortBy":sort}),
            &paths,
            &state,
        )
        .unwrap();
        assert_eq!(page["items"][0]["cardId"], "z");
    }
    for args in [
        json!({"days":0}),
        json!({"offset":-1}),
        json!({"includeAnswers":"true"}),
        json!({"limit":201}),
        json!({"tzOffsetMinutes":841}),
        json!({"sortBy":"unknown"}),
    ] {
        assert!(query("get_review_stats", &args, &paths, &state).is_err());
    }
}
