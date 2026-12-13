use super::super::GenerationInput;
use super::*;
use serde_json::json;

/// 按固定材料行号抽取题目，独立于模型和真实知识库。
fn questions(text: &str) -> Vec<Question> {
    let mut result = Vec::new();
    scan(&text.split('\n').collect::<Vec<_>>(), 0, &mut result);
    result
}

#[test]
/// 无标签讲解、编号的答案步骤和 CRLF 不进入题面。
fn numbered_headings_keep_answers_in_range_only() {
    let qs = questions("### 1. **为什么会阻塞？**\r\n\r\n因为等待。\r\n\r\n1. 分析原因\r\n2. 说明过程\r\n### **2. 如何恢复？**\r\n重新连接。\r\n### 普通说明\r\n正文");
    assert_eq!(qs.len(), 2);
    assert_eq!(qs[0].front, "1. 为什么会阻塞？");
    assert_eq!((qs[0].stem_end, qs[0].last), (0, 5));
    assert_eq!(qs[1].front, "2. 如何恢复？");
    assert_eq!(qs[1].last, 7);
}

#[test]
/// 共同情境下的多个分问保留在同一张卡里，解析里的步骤只作来源。
fn parent_keeps_numbered_parts_but_not_solution_steps() {
    let qs = questions("## 原题\n已知 x = 3，回答下列问题：\n1. 求 x²。\n2. 为什么？\n## 原文解析\n1. 计算平方\n2. 解释原因\n## 总结\n说明文字");
    assert_eq!(qs.len(), 1);
    assert_eq!(
        qs[0].front,
        "已知 x = 3，回答下列问题：\n1. 求 x²。\n2. 为什么？"
    );
    assert_eq!((qs[0].stem_end, qs[0].last), (3, 6));
    let qs =
        questions("第1题：已知 a。\n（1）求 b。\n（2）求 c。\n答案：略\n第2题：为什么？\n答案：略");
    assert_eq!(qs.len(), 2);
    assert!(qs[0].front.ends_with("（2）求 c。"));
}

#[test]
/// 区分 Q/A 解答、选项和独立的编号题。
fn distinguish_answers_options_and_sibling_questions() {
    let qs = questions("**Q: 谁？**\n\nA: 甲\nQ: 何时？\nA: 今天\n- **下列哪项正确？**\n- A: **甲**\n- B: 乙\n答案：A");
    assert_eq!(qs.len(), 3);
    assert_eq!(qs[0].front, "Q: 谁？");
    assert_eq!(qs[1].front, "Q: 何时？");
    assert_eq!(qs[2].front, "下列哪项正确？\nA: 甲\nB: 乙");
    assert_eq!(
        questions("1. 什么是甲？\n甲是…\n2. 什么是乙？\n乙是…").len(),
        2
    );
}

#[test]
/// 忽略普通编号步骤、单个反问和围栏内的示例。
fn ordinary_sections_and_fences_are_not_questions() {
    assert!(questions(
        "## 说明\n1. 分析背景\n2. 解释概念\n### 计算过程\n正文\n```\nQ: 谁？\nA: 甲\n```"
    )
    .is_empty());
}

#[test]
/// 混合制卡保留完整选项，显式关闭后允许重写，来源校验始终按原文。
fn restore_on_emit_respects_opt_out_and_raw_crlf_ranges() {
    let text = "### **1. 哪项正确？**\r\nA. 甲\r\nB. 乙\r\n答案：A\r\n### 2. 为什么？\r\n因为…";
    for preserve in [None, Some(true), Some(false)] {
        let mut input = GenerationInput {
            type_id: "mixed".into(),
            study_mode_id: "self-review".into(),
            note_title: "测试".into(),
            source_text: text.into(),
            images: vec![],
            requested_count: -1,
            context: None,
        };
        let mut session = GenerationSession::new(&input).unwrap();
        if let Some(value) = preserve {
            session
                .configure(
                    &mut input,
                    &json!({"options":{"preserveOriginalQuestions":value}}),
                )
                .unwrap();
        }
        if preserve != Some(false) {
            for (start, end, code) in [
                (1, 2, "INCOMPLETE_QUESTION"),
                (4, 4, "INCOMPLETE_QUESTION"),
                (1, 6, "AMBIGUOUS_QUESTION"),
            ] {
                let source = session
                    .resolve_item(
                        &input,
                        &json!({"sourceRange":{"startLine":start,"endLine":end}}),
                    )
                    .unwrap();
                assert_eq!(session.original_question(&source).unwrap_err().code, code);
            }
        }
        session.submit_plan(&input, json!({"items":[{"itemId":"a","keyword":"甲","sourceRange":{"startLine":1,"endLine":4},"imageRef":null}]})).unwrap();
        session.accept(&input, json!({"schema_version":1,"type_id":"qa","itemId":"a","fields":{"front":"改写","back":"甲","detail":""}})).unwrap();
        let expected = if preserve == Some(false) {
            "改写"
        } else {
            "1. 哪项正确？\nA. 甲\nB. 乙"
        };
        assert_eq!(session.preview_cards()[0].fields["front"], expected);
    }
}

/// 只有可靠题单才改变默认行为，普通讲解中的问号、目录和有序步骤不触发。
#[test]
fn only_reliable_prompts_restore_by_default() {
    for source in [
        "## 如何使用？\n先登录。\n1. 分析背景\n2. 解释概念",
        "为什么？\n这只是讲解中的设问。",
        "这里有疑问？没有。",
    ] {
        assert!(questions(source).is_empty());
    }
    let list = questions(
        "### 如何选择锁？\n1. 分析读写比例\n2. 说明延迟影响\n### 写多读少时结论会变吗？\n会变",
    );
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].front, "如何选择锁？");
    assert_eq!(
        questions("1. 比较进程和线程\n2. 简述内核切换的成本").len(),
        2
    );
    assert_eq!(
        questions("进程隔离如何实现？\n共享内存有哪些风险？").len(),
        2
    );
    let scenario = questions("1. 预算只有 5 毫秒，\n如何限制重试次数？\n答案：按耗时决策。");
    assert_eq!(scenario.len(), 1);
    assert_eq!(
        scenario[0].front,
        "1. 预算只有 5 毫秒，\n如何限制重试次数？"
    );
}

/// 先拒绝只取答案的范围，再用同一条计划修复，最终保留追问以及真实 UTF-16 锚点。
#[test]
fn original_question_can_be_repaired_before_writing_a_draft() {
    let text = "😀\n### 1. 读多写少时选哪种锁？写多时结论会变吗？\n答：需要比较两者的开销。\n### 2. 如何避免饥饿？\n考虑公平机制。";
    let input = GenerationInput {
        type_id: "qa".into(),
        study_mode_id: "self-review".into(),
        note_title: "面试".into(),
        source_text: text.into(),
        images: vec![],
        requested_count: -1,
        context: None,
    };
    let mut session = GenerationSession::new(&input).unwrap();
    let plan = |start, end| json!({"items":[{"itemId":"lock","keyword":"锁","sourceRange":{"startLine":start,"endLine":end}}]});
    for (start, end, expected) in [(3, 3, "INCOMPLETE_QUESTION"), (2, 5, "AMBIGUOUS_QUESTION")] {
        let result = session.submit_plan(&input, plan(start, end)).unwrap();
        assert_eq!(result.errors[0].code, expected);
        assert!(!result.pending_items[0].valid);
    }
    let fixed = session.submit_plan(&input, plan(2, 3)).unwrap();
    assert!(fixed.errors.is_empty() && fixed.pending_items[0].valid);
    let card = json!({"schema_version":1,"type_id":"qa","itemId":"lock","relation":"derived","fields":{"front":"锁是什么？","back":"比较两种负载下的开销。","detail":""}});
    session.accept(&input, card).unwrap();
    let cards = session.preview_cards();
    assert_eq!(
        cards[0].fields["front"],
        "1. 读多写少时选哪种锁？写多时结论会变吗？"
    );
    let source = cards[0].source.as_ref().unwrap();
    assert_eq!(source.relation.as_deref(), Some("direct"));
    assert_eq!(source.from, 3);
    assert!(crate::card_generation::validate_source(text, source));
    assert!(super::super::build_generation_prompt(&input)
        .unwrap()
        .0
        .contains("一题一张"));
    assert!(super::super::generation_mode_prompt(&input)
        .unwrap()
        .contains("一题一张"));
}
