//! 内置 Agent 和 MCP 共用请求约束。先固定全文，再把可读材料缩小到用户指定的区域。
use super::{input::MAX_COUNT, validate_generation_input, GenerationSession};
use crate::{
    error::CommandError,
    models::{CardSource, GenerationInput},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    #[default]
    Append,
    Supplement,
    Regenerate,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Options {
    pub avoid_duplicates: Option<bool>,
    pub preserve_original_questions: Option<bool>,
    pub attach_source: Option<bool>,
    pub include_rubric: Option<bool>,
    pub include_examples: Option<bool>,
    pub include_detail: Option<bool>,
    pub include_aliases: Option<bool>,
    pub difficulty: Option<String>,
    pub language: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Request {
    pub mode: Mode,
    scope: Option<Scope>,
    section: Option<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
    target_count: Option<usize>,
    pub options: Options,
    instructions: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Scope {
    headings: Option<Vec<String>>,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

impl GenerationSession {
    /// 两个入口只注册一份参数表，旧的 path + kind 调用默认追加。
    pub(crate) fn request_properties() -> Value {
        json!({
            "path":{"type":"string","description":"Markdown 笔记相对路径"},
            "kind":{"type":"string","enum":["qa","cloze","vocabulary","mixed"]},
            "mode":{"type":"string","enum":["append","supplement","regenerate"],"description":"默认追加；补充跳过旧卡已覆盖的来源；重生成仅预览差异并允许新增"},
            "scope":{"type":"object","additionalProperties":false,"description":"按多个 Markdown 标题（含子章节）选取，可用原文行号进一步限定。与旧 section/startLine/endLine 互斥","properties":{
                "headings":{"type":"array","minItems":1,"items":{"type":"string","minLength":1}},
                "startLine":{"type":"integer","minimum":1,"description":"原文首行，默认 1"},
                "endLine":{"type":"integer","minimum":1,"description":"原文末行，默认文末，包含该行"}
            }},
            "section":{"type":"string","description":"唯一 Markdown 标题，包含子章节。与起止行互斥"},
            "startLine":{"type":"integer","minimum":1,"description":"原笔记起始行，1 起，与 endLine 同传"},
            "endLine":{"type":"integer","minimum":1,"description":"原笔记结束行，包含该行"},
            "targetCount":{"type":"integer","minimum":1,"maximum":MAX_COUNT,"description":"目标张数兼上限，材料不足时允许提前结束"},
            "options":{"type":"object","additionalProperties":false,"properties":{
                "avoidDuplicates":{"type":"boolean","description":"默认去重。false 允许同一来源、考点的不同提问，卡片身份仍须唯一"},
                "preserveOriginalQuestions":{"type":"boolean","description":"默认自动识别题单；true 也保留零散原题，false 允许重新拟题"},
                "attachSource":{"type":"boolean","description":"默认附加原文和位置，false 仅在生成时验证来源"},
                "includeRubric":{"type":"boolean","description":"问答卡采分点"},
                "includeExamples":{"type":"boolean","description":"单词例句"},
                "includeAliases":{"type":"boolean","description":"单词可接受答案"},
                "includeDetail":{"type":"boolean","description":"补充说明或音标"},
                "difficulty":{"type":"string","enum":["easy","medium","hard"]},
                "language":{"type":"string","description":"问题、答案及解释的语言"}
            }},
            "instructions":{"type":"string","maxLength":2000,"description":"用户对考点、角度或表达的额外要求"}
        })
    }

    /// 只在开始时调用；材料、计划和身份索引从此不再依赖实时笔记。
    pub(crate) fn configure(
        &mut self,
        input: &mut GenerationInput,
        args: &Value,
    ) -> Result<Value, CommandError> {
        let mut payload = args.clone();
        let object = payload
            .as_object_mut()
            .ok_or_else(|| CommandError::validation("生成参数必须是对象"))?;
        object.remove("path");
        object.remove("kind");
        let mut request: Request = serde_json::from_value(payload)
            .map_err(|_| CommandError::validation("生成模式、范围或选项不符合工具定义"))?;
        if request
            .target_count
            .is_some_and(|n| !(1..=MAX_COUNT).contains(&n))
            || request.instructions.chars().count() > 2000
            || request
                .options
                .language
                .as_ref()
                .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 64)
            || request
                .options
                .difficulty
                .as_deref()
                .is_some_and(|s| !["easy", "medium", "hard"].contains(&s))
        {
            return Err(CommandError::validation(
                format!("目标数须为 1–{MAX_COUNT}，指令最多 2000 字，语言最多 64 字，难度为 easy/medium/hard"),
            ));
        }
        let options = &request.options;
        let allows_qa = super::profile::allows(&input.type_id, "qa");
        if ((options.include_rubric == Some(true)
            || options.preserve_original_questions == Some(true))
            && !allows_qa)
            || ((options.include_examples.is_some() || options.include_aliases.is_some())
                && !super::profile::allows(&input.type_id, "vocabulary"))
        {
            return Err(CommandError::validation(
                "保留原题与采分点仅适用于问答卡，例句与别名仅适用于单词卡",
            ));
        }
        let lines: Vec<_> = self.document.split('\n').collect();
        let ranges = request.ranges(&lines)?;
        if !ranges.is_empty() {
            let mut offsets = vec![0];
            for line in &lines {
                offsets.push(offsets.last().unwrap() + line.encode_utf16().count() + 1);
            }
            self.scopes = ranges
                .iter()
                .map(|&(first, last)| CardSource {
                    from: offsets[first - 1],
                    to: offsets[last] - 1,
                    excerpt: lines[first - 1..last].join("\n"),
                    ..Default::default()
                })
                .collect();
            self.line_numbers = ranges.iter().flat_map(|&(a, b)| a..=b).collect();
            self.questions.take();
            self.snapshot = self
                .scopes
                .iter()
                .map(|s| s.excerpt.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            input.source_text.clone_from(&self.snapshot);
            if let Some(context) = input.context.as_mut() {
                context.selection = (self.scopes.len() == 1).then(|| self.scopes[0].clone());
            }
            if request.scope.is_none() {
                request.start_line = Some(ranges[0].0);
                request.end_line = Some(ranges[0].1);
            }
        }
        input.requested_count = request.target_count.map_or(-1, |n| n as i32);
        self.target = request.target_count;
        if let Some(rubric) = options.include_rubric.filter(|_| allows_qa) {
            input.study_mode_id = if rubric { "ai-review" } else { "self-review" }.into();
        }
        validate_generation_input(input)?;
        if request.mode == Mode::Regenerate {
            self.identities.clear();
        }
        // 范围外的旧卡只用于判重，不把其他章节的正文带入模型上下文。
        let covered: Vec<_> = self.previous.iter().filter(|card| self.in_scope(card)).take(80)
            .map(|card| json!({"kind":card.kind,"front":card.front.chars().take(120).collect::<String>()})).collect();
        let guidance = match request.mode {
            Mode::Append => "按指定要求追加新考点。",
            Mode::Supplement if options.avoid_duplicates == Some(false) => {
                "优先补缺，允许复用已覆盖的原文。"
            }
            Mode::Supplement => "优先寻找缺漏，避开已有卡片覆盖的原文区间。",
            Mode::Regenerate => {
                "重新生成草稿，按旧卡展示差异。同身份只对照，新身份可另行采纳。禁止修改或删除旧卡。"
            }
        };
        let duplicates = if options.avoid_duplicates == Some(false) {
            "同一考点可用不同 itemId 保留不同提问，卡片身份仍须唯一。"
        } else {
            "避免重复考点。"
        };
        let questions =
            super::questions::guidance(&input.type_id, options.preserve_original_questions);
        let guidance =
            format!("{guidance}{duplicates}{questions}即使关闭附加来源也必须提供有效来源。");
        let result = json!({"request":request,"guidance":guidance,"existingCards":covered});
        self.request = request;
        Ok(result)
    }
}

impl Request {
    /// 按文档顺序合并父子章节，再与可选的原文行窗口求交。
    fn ranges(&self, lines: &[&str]) -> Result<Vec<(usize, usize)>, CommandError> {
        let invalid = || CommandError::validation("生成范围为空、越界或与旧范围参数冲突");
        let (titles, first, last) =
            match (&self.scope, &self.section, self.start_line, self.end_line) {
                (None, None, None, None) => return Ok(Vec::new()),
                (None, Some(title), None, None) => {
                    (Some(std::slice::from_ref(title)), 1, lines.len())
                }
                (None, None, Some(a), Some(b)) => (None, a, b),
                (Some(scope), None, None, None) => (
                    scope.headings.as_deref(),
                    scope.start_line.unwrap_or(1),
                    scope.end_line.unwrap_or(lines.len()),
                ),
                _ => return Err(invalid()),
            };
        if first == 0 || first > last || last > lines.len() {
            return Err(invalid());
        }
        let Some(titles) = titles else {
            return Ok(vec![(first, last)]);
        };
        let selected = section_lines(lines, titles)?;
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for number in first..=last {
            if selected[number - 1] {
                match ranges.last_mut() {
                    Some((_, end)) if *end + 1 == number => *end = number,
                    _ => ranges.push((number, number)),
                }
            }
        }
        if ranges.is_empty() {
            return Err(invalid());
        }
        Ok(ranges)
    }
}

/// ATX 标题包含下级章节；忽略围栏内的示例标题，重名时要求改用行号。
fn section_lines(lines: &[&str], titles: &[String]) -> Result<Vec<bool>, CommandError> {
    let mut wanted: std::collections::HashMap<_, _> = titles
        .iter()
        .map(|s| (s.trim().trim_start_matches('#').trim(), false))
        .collect();
    if wanted.is_empty() || wanted.contains_key("") {
        return Err(CommandError::validation("章节标题不能为空"));
    }
    let mut fence = None;
    let mut depth = None;
    let mut selected = vec![false; lines.len()];
    for (i, line) in lines.iter().enumerate() {
        selected[i] = depth.is_some();
        let text = line.trim_start_matches(' ');
        if line.len() - text.len() > 3 {
            continue;
        }
        if let Some((mark, len)) = fence {
            if text.starts_with(mark)
                && text.trim_end_matches(char::is_whitespace).len() >= len
                && text.trim_end().trim_matches(mark).is_empty()
            {
                fence = None;
            }
            continue;
        }
        if let Some(mark) = text.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let len = text.len() - text.trim_start_matches(mark).len();
            if len >= 3 {
                fence = Some((mark, len));
            }
            continue;
        }
        let rest = text.trim_start_matches('#');
        let level = text.len() - rest.len();
        if !(1..=6).contains(&level) || !rest.starts_with(char::is_whitespace) {
            continue;
        }
        if depth.is_some_and(|current| level <= current) {
            depth = None;
        }
        let name = rest.trim_end();
        let stripped = name.trim_end_matches('#');
        let name = if stripped.ends_with(char::is_whitespace) {
            stripped
        } else {
            name
        };
        if let Some(found) = wanted.get_mut(name.trim()) {
            if *found {
                return Err(CommandError::validation("章节标题重复，请改用原笔记行范围"));
            }
            *found = true;
            // 同时指定父子章节时，保留外层深度，避免遗漏后续兄弟章节。
            depth.get_or_insert(level);
        }
        selected[i] = depth.is_some();
    }
    if wanted.values().any(|found| !*found) {
        return Err(CommandError::validation("未找到指定章节"));
    }
    Ok(selected)
}
