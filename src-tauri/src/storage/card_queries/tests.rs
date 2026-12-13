use super::*;
use crate::storage::testutil;

/// 用真实查询入口验证授权、跨文档排序及分页，强命中故意放在后一个文件。
#[tokio::test]
async fn semantic_scope_ranking_and_paging() {
    let (storage, _config, vault) = testutil::test_storage().await;
    for (path, cards) in [
        (
            "a.md",
            json!([
                {"kind":"qa","front":"运行环境","back":"字节码","detail":"Java 虚拟机"},
                {"kind":"qa","front":"执行者","back":"解释执行","rubric":["JVM"]},
                {"kind":"qa","front":"平台","back":"Java虚拟机"},
                {"kind":"qa","front":"什么是 JVMCI？","back":"Java 接口"}
            ]),
        ),
        (
            "b.md",
            json!([
                {"kind":"qa","front":"Java 虚拟机是什么？","back":"运行环境"},
                {"kind":"qa","front":"jvm 的定义","back":"运行环境"}
            ]),
        ),
    ] {
        std::fs::write(vault.path().join(path), "正文").unwrap();
        storage
            .card_tool("create_cards", &json!({"path":path,"cards":cards}), &[])
            .unwrap();
    }
    let scope = ["a.md".to_string(), "b.md".to_string()];
    let mut args = json!({"query":"什么是 JVM？","mode":"semantic",
        "relatedTerms":["JVM","Java 虚拟机"],"limit":2});
    let search =
        |args: &Value, scope: &[String]| storage.card_tool("search_cards", args, scope).unwrap();
    let first = search(&args, &scope);
    assert_eq!(first["total"], 5);
    assert_eq!(first["items"][0]["front"], "Java 虚拟机是什么？");
    assert_eq!(first["items"][0]["matchEvidence"]["term"], "Java 虚拟机");
    assert_eq!(first["items"][1]["front"], "jvm 的定义");
    assert_eq!(first["nextOffset"], 2);
    args["offset"] = first["nextOffset"].clone();
    let second = search(&args, &scope);
    assert_eq!(second["items"][0]["matchEvidence"]["field"], "back");
    assert_eq!(second["items"][1]["matchEvidence"]["field"], "rubric");
    args["offset"] = json!(4);
    let last = search(&args, &scope);
    assert_eq!(last["items"][0]["matchEvidence"]["field"], "detail");
    assert_eq!(last["hasMore"], false);
    args["offset"] = json!(0);
    assert_eq!(search(&args, &scope[..1])["total"], 3);
    args["paths"] = json!(["a.md"]);
    assert_eq!(
        storage
            .card_tool("search_cards", &args, &scope[1..])
            .unwrap_err()
            .code,
        "AGENT_SCOPE_DENIED"
    );
    args["fields"] = json!(["rubric"]);
    assert_eq!(search(&args, &scope)["total"], 1);
    args["cardIds"] = json!([first["items"][0]["id"]]);
    assert_eq!(search(&args, &scope)["total"], 0);
}

/// 只重合提问模板或一个技术词不能推断为同考点，概念别名由调用方给出。
#[test]
fn paraphrases_and_weak_matches() {
    let args = json!({"query":"如何避免缓存穿透", "relatedTerms":["防止缓存穿透","布隆过滤器"]});
    let query = semantic::Query::new(&args);
    let evidence = |text: &str| {
        query
            .best(std::iter::once(("front", text)))
            .map(|hit| json!(hit))
    };
    assert_eq!(evidence("怎样避免缓存穿透").unwrap()["method"], "overlap");
    assert_eq!(
        evidence("布隆过滤器有何用途").unwrap()["term"],
        "布隆过滤器"
    );
    assert!(evidence("如何避免线程死锁").is_none());
    assert!(evidence("如何设置缓存").is_none());
    let gc = semantic::Query::new(&json!({"query":"垃圾回收", "relatedTerms":["GC"]}));
    assert!(gc.best([("back", "gc触发条件")].into_iter()).is_some());
    assert!(gc.best([("back", "GCC")].into_iter()).is_none());
}

/// 默认关键词保持连续子串、完整字段与暂停卡可见性，同考点默认只看可复习卡。
#[tokio::test]
async fn keyword_compatibility_and_reviewable_status() {
    let (storage, _config, vault) = testutil::test_storage().await;
    std::fs::write(vault.path().join("a.md"), "初版").unwrap();
    let cards: Vec<_> = ["JVM 内存", "JVM 内存", "JVM 内存", "JVM 内存", "JVM 堆内存"]
        .iter()
        .enumerate()
        .map(|(i, text)| {
            json!({"kind":"qa","front":format!("问题{i}"),
            "back":format!("{}{text}", "字".repeat(300))})
        })
        .collect();
    let call = |name: &str, args: Value| storage.card_tool(name, &args, &[]).unwrap();
    call("create_cards", json!({"path":"a.md","cards":cards}));
    let all = call("list_cards", json!({"path":"a.md"}));
    for (i, status) in [(1usize, "suspended"), (2, "archived"), (3, "trashed")] {
        let id = &all["items"][i]["id"];
        if status == "trashed" {
            call(
                "delete_card",
                json!({"path":"a.md","cardId":id,"confirmDelete":true}),
            );
        } else {
            call(
                "set_card_status",
                json!({"path":"a.md","cardIds":[id],"status":status}),
            );
        }
    }
    let mut args = json!({"path":"a.md","query":"jvm 内存","fields":["back"]});
    let page = call("search_cards", args.clone());
    assert_eq!(page["total"], 2);
    assert!(page["items"][0].get("matchEvidence").is_none());
    args["mode"] = json!("keyword");
    args["relatedTerms"] = json!(["JVM"]);
    assert_eq!(call("search_cards", args.clone()), page);
    args["mode"] = json!("semantic");
    let active = call("search_cards", args.clone());
    assert_eq!(active["total"], 2);
    assert!(active["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["status"] == "active"));
    assert_eq!(active["revision"], page["revision"]);
    args["statuses"] = json!(["suspended"]);
    assert_eq!(call("search_cards", args)["total"], 1);
}
