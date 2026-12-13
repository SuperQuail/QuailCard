//! 只索引选中材料内的题块。还原卡面时不改写来源或扩大权限。
use super::{generation_error, profile, sources, GenerationCallError, GenerationSession};
use regex::Regex;
use std::sync::LazyLock;

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;

/// 独立拆卡、对话和 MCP 启动回执共用制卡规则。
pub(super) fn guidance(kind: &str, preserve: Option<bool>) -> &'static str {
    if !profile::allows(kind, "qa") {
        return "";
    }
    if preserve == Some(false) {
        return "preserveOriginalQuestions=false，允许按要求重新拟题。";
    }
    "除非显式设置 preserveOriginalQuestions=false，遇到题单、习题或问答列表，优先一题一张 qa（mixed 也优先用 qa），整道原题视作一个考点。每题单独规划 sourceRange，包含完整题面及对应解答，不跨题、不只选答案。front 保留原题措辞、难度、场景、限定条件、全部子问和所有选项，不含答案或解析。back 和启用的 rubric 采分点优先依据原有解答与解析，逐问覆盖。禁止为凑数从答案抽简单定义或拆成低难度小题。普通讲解材料照常提炼考点。"
}

pub(super) struct Question {
    first: usize,
    last: usize,
    stem_end: usize,
    raw_stem: String,
    front: String,
}

impl GenerationSession {
    /// 快照在原文行号不连续处切断，避免把不同章节中的材料拼成一道题。
    fn question_index(&self) -> Vec<Question> {
        let lines: Vec<_> = self.snapshot.split('\n').collect();
        let mut result = Vec::new();
        let mut start = 0;
        for (i, pair) in self.line_numbers.windows(2).enumerate() {
            if pair[1] != pair[0] + 1 {
                scan(&lines[start..=i], start, &mut result);
                start = i + 1;
            }
        }
        scan(&lines[start..], start, &mut result);
        result
    }

    /// 同一选区须含完整题面，答案片段和跨题范围返回可按原 itemId 修复的错误。
    pub(super) fn original_question(
        &self,
        source: &sources::ResolvedSource,
    ) -> Result<Option<String>, GenerationCallError> {
        let questions = self.questions.get_or_init(|| self.question_index());
        if let Some((first, last)) = source.lines {
            let mut hits = questions
                .iter()
                .filter(|q| q.first <= last && q.last >= first);
            if let Some(q) = hits.next() {
                if hits.next().is_some() {
                    return Err(generation_error(
                        "AMBIGUOUS_QUESTION",
                        "来源跨越多道原题，请用 plan_cards 修改该 itemId，每题单独指定 sourceRange",
                    ));
                }
                if first > q.first || last < q.stem_end || !source.excerpt.contains(&q.raw_stem) {
                    let number = |i: usize| self.line_numbers.get(i).copied().unwrap_or(i + 1);
                    return Err(generation_error("INCOMPLETE_QUESTION", format!("请用 plan_cards 修复该 itemId，sourceRange 至少覆盖原题第 {}–{} 行及所有选项，再依据原解答逐问作答", number(q.first), number(q.stem_end))));
                }
                return Ok(Some(q.front.clone()));
            }
        } else if source.unresolved_text && !questions.is_empty() {
            return Err(generation_error(
                "AMBIGUOUS_QUESTION",
                "摘录位置不唯一，请用 sourceRange 指明完整原题行号",
            ));
        }
        if self.request.options.preserve_original_questions == Some(true) && source.lines.is_some()
        {
            return sources::original_question(&source.excerpt);
        }
        Ok(None)
    }
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:第\s*[0-9一二三四五六七八九十]+\s*题|(?:题目?|问题|Q)\s*\d+|(?:\d+|[一二三四五六七八九十]+)[.．、)）:：]|[（(]\d+[）)])").unwrap()
});
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:题目|问题|问|question|Q)\s*[:：]|【(?:题目|问题|问)】|第\s*[0-9一二三四五六七八九十]+\s*题|(?:问题|题目|Q)\s*\d+)").unwrap()
});
static TASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:请|试述|简述|论述|分析|比较|说明|解释|计算|求|证明|判断|指出|列举|设计|如何|为什么|什么是|下列|以下|给定|已知)").unwrap()
});
static ANSWER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\*\*|__)?(?:【(?:参考答案|正确答案|答案|解析|解答|答)】|(?:参考答案|正确答案|答案解析|答案|解析|解答|\b答|\banswer|\bexplanation)(?:\*\*|__)?\s*[:：])").unwrap()
});
static CHOICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[（(]?[A-HＡ-Ｈ][.．、)）:：]").unwrap());
static BOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\*\*([^*]+)\*\*|__([^_]+)__").unwrap());

/// 仅去掉行首标题、引用与无序列表语法，题号、负号和代码中的标点都保留。
fn content(line: &str) -> &str {
    let text = line
        .trim()
        .trim_start_matches('>')
        .trim_start()
        .trim_start_matches('#')
        .trim_start();
    for prefix in ["- ", "* ", "+ "] {
        if let Some(inner) = text.strip_prefix(prefix) {
            return inner.trim_start();
        }
    }
    text
}

/// A: 既可能是答案也可能是选项。紧跟 B 选项时按选项处理。
fn answer_at(text: &str, next: &str) -> Option<usize> {
    let plain = text.trim_matches(['*', '_']);
    if ((plain.starts_with("A:") || plain.starts_with("A："))
        && !(next.starts_with(['B', 'Ｂ']) && CHOICE.is_match(next)))
        || matches!(
            plain,
            "参考答案" | "答案" | "解析" | "原文解析" | "答案解析" | "解答" | "Answer"
        )
    {
        return Some(0);
    }
    ANSWER.find(text).map(|m| m.start())
}

/// 每行只做一次边界判断。普通编号步骤没有提问信号时不当作试题。
struct Row<'a> {
    text: &'a str,
    heading: bool,
    numbered: bool,
    labelled: bool,
    interrogative: bool,
    task: bool,
    choice: bool,
    answer: Option<usize>,
    bullet: bool,
    fenced: bool,
}

/// 先倒序登记相邻非空行，让空行分隔的问答、选项和 A/B 前缀仍能对应。
fn rows<'a>(lines: &[&'a str]) -> Vec<Row<'a>> {
    let mut next = "";
    let mut rows: Vec<_> = lines
        .iter()
        .rev()
        .map(|line| {
            let text = content(line);
            let answer = answer_at(text, next);
            let stem = text[..answer.unwrap_or(text.len())]
                .trim()
                .trim_matches(['*', '_']);
            let body = NUMBER.replace(stem, "");
            let body = body.trim_start_matches([' ', ':', '：', '.', '、', '*']);
            if !text.is_empty() {
                next = text.trim_start_matches(['*', '_']);
            }
            Row {
                text,
                answer,
                heading: line.trim_start().starts_with('#'),
                bullet: ["- ", "* ", "+ "]
                    .iter()
                    .any(|s| line.trim_start().starts_with(s)),
                numbered: NUMBER.is_match(stem),
                labelled: LABEL.is_match(stem),
                interrogative: stem.ends_with(['?', '？'])
                    || stem.contains("？（")
                    || stem.contains("？("),
                task: TASK.is_match(body),
                choice: CHOICE.is_match(stem),
                fenced: false,
            }
        })
        .collect();
    rows.reverse();
    let mut fence = None;
    for (row, line) in rows.iter_mut().zip(lines) {
        let raw = line.trim_start();
        if let Some(mark) = fence {
            row.fenced = true;
            if raw.starts_with(mark) {
                fence = None;
            }
        } else if raw.starts_with("```") || raw.starts_with("~~~") {
            fence = Some(&raw[..3]);
            row.fenced = true;
        }
    }
    rows
}

impl Row<'_> {
    /// 只有连续出现的独立问句才按无标记题单处理，正文里偶尔出现问号不触发。
    fn bare_question(&self) -> bool {
        self.interrogative
            && !self.heading
            && !self.numbered
            && !self.bullet
            && !self.labelled
            && !self.choice
    }

    /// 题目有共同背景时，编号分问和题后列举的解题步骤要分开。
    fn multipart(&self, next: Option<&Self>) -> bool {
        let intro = ["回答下列", "回答以下", "下列问题", "以下问题"]
            .iter()
            .any(|s| self.text.contains(s));
        let scenario = self.text.contains("已知")
            || self.text.contains("给定")
            || self.labelled
            || self.text.ends_with([':', '：']);
        intro
            || (scenario
                && next.is_some_and(|r| r.numbered && (r.task || r.interrogative) && !r.labelled))
    }

    /// 无问号指令须有题号、答案、选项或其他试题标记，避免把普通章节标题当成题目。
    fn starts_question(
        &self,
        previous: Option<&Self>,
        next: Option<&Self>,
        question_headings: usize,
    ) -> bool {
        let paired = self.answer.is_some() || next.is_some_and(|r| r.answer == Some(0));
        let choices = next.is_some_and(|r| r.choice);
        if self.labelled
            || choices
            || (paired && (self.task || self.numbered || self.interrogative))
        {
            return true;
        }
        if self.interrogative {
            return self.numbered
                || self.bullet
                || (self.heading && question_headings > 1)
                || (self.bare_question()
                    && (previous.is_some_and(Self::bare_question)
                        || next.is_some_and(Self::bare_question)));
        }
        if self.numbered && next.is_some_and(Self::bare_question) {
            return true;
        }
        self.task
            && (self.numbered || self.bullet)
            && [
                "请",
                "简述",
                "试述",
                "论述",
                "比较",
                "证明",
                "列举",
                "如何",
                "为什么",
                "什么是",
            ]
            .iter()
            .any(|s| self.text.contains(s))
    }
}

/// 先按同级题目或章节划定选材边界，再从每一块的开头读取题面。
fn scan(lines: &[&str], base: usize, result: &mut Vec<Question>) {
    let rows = rows(lines);
    let visible: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.fenced && !row.text.is_empty())
        .collect();
    let heading_count = visible
        .iter()
        .filter(|(_, row)| row.heading && row.interrogative)
        .count();
    let mut boundaries = Vec::new();
    let mut in_parts = false;
    for (pos, &(i, row)) in visible.iter().enumerate() {
        if row.answer == Some(0) {
            in_parts = false;
            continue;
        }
        if row.choice {
            continue;
        }
        let previous = pos.checked_sub(1).map(|n| visible[n].1);
        let next = visible.get(pos + 1).map(|pair| pair.1);
        // 带编号的情境后紧跟独立问句时，答案标记属于整题，不在问句处另起一题。
        if row.bare_question()
            && previous.is_some_and(|p| {
                (p.numbered || p.labelled) && !p.interrogative && p.answer.is_none()
            })
        {
            continue;
        }
        // 同一情境内的分问共用题干，答案或新题标签结束分组。
        if in_parts
            && !row.labelled
            && !row.heading
            && (row.numbered || row.bullet || row.bare_question())
        {
            continue;
        }
        let multipart = row.multipart(next);
        let question = multipart || row.starts_question(previous, next, heading_count);
        if row.heading || question {
            boundaries.push((i, question, multipart));
            in_parts = multipart;
        }
    }
    for (index, &(start, question, multipart)) in boundaries.iter().enumerate() {
        if !question {
            continue;
        }
        let end = boundaries.get(index + 1).map_or(rows.len(), |next| next.0);
        result.push(read_question(lines, &rows, base, start, end, multipart));
    }
}

/// 无标签的讲解只用于背面。题面保留前置情境、分问和选项，另存未清理的原文供逐字校验。
fn read_question(
    lines: &[&str],
    rows: &[Row<'_>],
    base: usize,
    start: usize,
    end: usize,
    multipart: bool,
) -> Question {
    let mut stem_end = start;
    let mut front = Vec::new();
    let mut last = end - 1;
    let mut raw_parts = Vec::new();
    for (i, row) in rows.iter().enumerate().take(end).skip(start) {
        if row.fenced || row.answer == Some(0) {
            break;
        }
        let raw = lines[i];
        if row.text.is_empty() {
            raw_parts.push(raw);
            continue;
        }
        let sub = multipart && (row.numbered || row.bullet || row.bare_question());
        let continuation = !rows[start].interrogative && stem_end == start && row.bare_question();
        if i != start && !row.choice && !sub && !continuation {
            break;
        }
        let part = row.text[..row.answer.unwrap_or(row.text.len())].trim_end();
        front.push(BOLD.replace_all(part, "$1$2").into_owned());
        stem_end = i;
        if row.answer.is_some() {
            let suffix = row.text.len() - part.len();
            raw_parts.push(&raw[..raw.trim_end().len() - suffix]);
            if i == start {
                last = i;
            }
            break;
        }
        raw_parts.push(raw);
    }
    Question {
        first: base + start,
        last: base + last,
        stem_end: base + stem_end,
        raw_stem: raw_parts.join("\n").trim().to_owned(),
        front: front.join("\n"),
    }
}
