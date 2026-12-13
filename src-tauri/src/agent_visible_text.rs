//! 只处理助手展示文字，工具交换、验收引用和用户输入仍保留原值。
use regex::Regex;
use std::sync::LazyLock;

static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:(?:^|[^a-z])(?:ids?|uuids?)(?:$|[^a-z])|(?:card|task|undo|goal|message|call)ids?|标识符|内部编号|收据|receiptrefs?|resultrefs?|工具调用编号)").unwrap()
});
static ASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)列|给|显示|展示|提供|返回|输出|保留|打印|贴|查看|告诉|哪些|多少|是什么|清单|列表|\b(?:list|show|give|include|print|return|display|what|which)\b").unwrap()
});

/// 仅按本次用户的明确展示需求放行，不把正文里偶然出现的 ID 当作请求。
pub(crate) fn requested(input: &str) -> bool {
    input
        .split(['，', '。', '；', '\n', ',', ';'])
        .any(|clause| {
            REQUEST.is_match(clause)
                && ASK.is_match(clause)
                && !["不要", "不必", "无需", "别列", "隐藏", "don't", "do not"]
                    .iter()
                    .any(|word| clause.contains(*word))
        })
}

// 只识别机器引用和明确的内部字段，普通数字、短编号与单个无标签 UUID 仍可用于回答。
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|(?-u:\b))(?:tool|message|task|change|subagent|card):[a-z0-9_-]+|(?-u:\b)(?:call_|toolu_|fc_)[a-z0-9_-]{5,}").unwrap()
});
static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:receiptRefs?|resultRefs?|sourceVersion|goalRevision|criterionIndex|goalId|undoId|changeId|adoptedIds|cardIds?|tool_call_id|收据引用|内部收据|卡片\s*ID列表)["'`*\s]*[:：=]|(?:收据|receipts?|evidence|artifacts)["'`*\s]*[:：=]\s*[\[{]"#).unwrap()
});
static ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|[0-9a-f]{24,}|(?:card|task|msg|id)[_-][a-z0-9_-]{6,}").unwrap()
});
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:内部|验收|工具|完成)?(?:收据|证据|引用|凭据|receipts?|evidence|artifacts|(?:卡片|任务)?\s*ids?(?:列表|清单)?)[\s:：`*]*$").unwrap()
});

/// 从完整快照重新判断跨增量的字段和列表，不能把逐块清洗的结果拼接当作最终正文。
pub(crate) fn clean(text: &str, requested: bool) -> String {
    if requested || text.is_empty() {
        return text.to_owned();
    }
    let list = ID.find_iter(text).nth(2).is_some();
    let mut output = String::new();
    let mut changed = false;
    // 按句处理，避免一条内部引用吞掉同一行的后续结论，也避免长列表递归。
    for line in text.split_inclusive(['\n', '。', '；']) {
        let first = [
            FIELD.find(line),
            REFERENCE.find(line),
            ID.find(line)
                .filter(|id| list || LABEL.is_match(&line[..id.start()])),
        ]
        .into_iter()
        .flatten()
        .map(|hit| hit.start())
        .min();
        let Some(index) = first else {
            output.push_str(line);
            continue;
        };
        changed = true;
        let prefix = LABEL.replace(&line[..index], "");
        let prefix = prefix.trim_end_matches([
            ' ', '\t', '`', '"', '[', '{', '（', '(', '，', ',', '：', ':', '*', '-',
        ]);
        if !prefix.trim().is_empty() {
            output.push_str(prefix);
            if let Some(end) = line
                .chars()
                .last()
                .filter(|c| matches!(*c, '\n' | '。' | '；'))
            {
                output.push(end);
            }
        }
    }
    if changed {
        output.trim_end().to_owned()
    } else {
        output
    }
}

/// 流末的机器前缀暂缓展示，普通文字继续逐块到达，完整内容以落盘消息为准。
pub(crate) fn live(text: &str, requested: bool) -> String {
    if requested {
        return text.to_owned();
    }
    static PENDING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:tool:|message:|task:|change:|subagent:|card:|call_|toolu_|fc_|[0-9a-f]{8}-[0-9a-f-]*|[0-9a-f]{16,}|(?:card|task|msg|id)[_-])[a-z0-9_-]*$").unwrap()
    });
    // 在判定是否为多行列表之前也不展示前两个身份，单个普通 UUID 待正文提交后恢复。
    let visible = clean(text, false);
    let visible = ID.replace_all(&visible, "");
    PENDING.replace(&visible, "").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 连续编号跨行或分片到达时不泄露，正常说明及显式要求的身份完整保留。
    #[test]
    fn lists_and_normal_prose_have_distinct_visibility() {
        let id = "01923abc-4567-7890-abcd-123456789012";
        let text = format!("整理了 3 张卡片。\n- {id}\n- {id}\n- {id}\n可以开始复习。");
        assert_eq!(clean(&text, false), "整理了 3 张卡片。\n可以开始复习。");
        assert!(!live(&format!("{id}, {id}, 01923abc-4567"), false).contains("01923abc"));
        assert_eq!(clean(&text, requested("请列出卡片ID")), text);
        assert!(requested("show the UUIDs"));
        assert!(!requested("不要列出 ID，只给数量"));
        let normal = format!("示例 {id}，第 1、2、3 页的编号分别为 10、20、30。\n");
        assert_eq!(clean(&normal, false), normal);
        assert_eq!(
            clean("已整理。收据：tool:call_1；请复习。", false),
            "已整理。请复习。"
        );
        assert_eq!(
            clean(r#"收据：{"path":"a.md","adoptedIds":["private"]}"#, false),
            ""
        );
    }
}
