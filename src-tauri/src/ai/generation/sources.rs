use super::{generation_error, GenerationCallError, GenerationSession};
use crate::{
    card_generation::resolve_source,
    models::{CardSource, GenerationInput},
};
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ResolvedSource {
    pub excerpt: String,
    pub source: Option<CardSource>,
    pub unresolved_text: bool,
    /// 快照内从零开始的闭区间，独立于持久化的全文 UTF-16 锚点。
    pub lines: Option<(usize, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceRange {
    start_line: usize,
    end_line: usize,
}

impl GenerationSession {
    /// 来源选择只能指向创建会话时固定的材料，不读取模型可修改的笔记。
    pub(super) fn resolve_item(
        &self,
        input: &GenerationInput,
        item: &serde_json::Value,
    ) -> Result<ResolvedSource, GenerationCallError> {
        let range = item.get("sourceRange").filter(|v| !v.is_null());
        let image = item.get("imageRef").filter(|v| !v.is_null());
        if range.is_some() && image.is_some() {
            return Err(generation_error(
                "INVALID_SOURCE",
                "sourceRange 与 imageRef 只能提供一个",
            ));
        }
        if let Some(range) = range {
            let range: SourceRange = serde_json::from_value(range.clone())
                .map_err(|_| generation_error("INVALID_SOURCE_RANGE", "行号必须是正整数"))?;
            // 分页可跳过未选章节，单条来源绝不能跨过这些空隙。
            let (material, first) = if self.line_numbers.is_empty() {
                (&self.snapshot, range.start_line.saturating_sub(1))
            } else {
                let start = self.line_numbers.binary_search(&range.start_line);
                let end = self.line_numbers.binary_search(&range.end_line);
                if !matches!((start, end), (Ok(a), Ok(b)) if b >= a && b - a == range.end_line - range.start_line)
                {
                    return Err(generation_error(
                        "INVALID_SOURCE_RANGE",
                        "请使用选中范围内连续的原文行号",
                    ));
                }
                (&self.document, start.expect("validated selected line"))
            };
            let lines: Vec<&str> = material.split('\n').collect();
            if range.start_line == 0
                || range.end_line < range.start_line
                || range.end_line > lines.len()
            {
                return Err(generation_error(
                    "INVALID_SOURCE_RANGE",
                    "行号超出固定材料范围或顺序无效",
                ));
            }
            let start = lines[..range.start_line - 1]
                .iter()
                .map(|s| s.len() + 1)
                .sum::<usize>();
            let end = start
                + lines[range.start_line - 1..range.end_line]
                    .iter()
                    .map(|s| s.len())
                    .sum::<usize>()
                + range.end_line
                - range.start_line;
            let excerpt = material[start..end].to_string();
            if excerpt.chars().count() > 4_000 {
                return Err(generation_error(
                    "INVALID_SOURCE_RANGE",
                    "来源超过 4000 字符，请缩小 sourceRange",
                ));
            }
            if excerpt.trim().is_empty() {
                return Err(generation_error("INVALID_SOURCE", "来源不能只有空白"));
            }
            let scope = self.scopes.first();
            let base = if &self.document == material {
                Some(0)
            } else {
                resolve_source(&self.document, &self.snapshot, scope).map(|s| s.from)
            };
            let source = base.and_then(|base| {
                let scope = CardSource {
                    from: base + material[..start].encode_utf16().count(),
                    to: base + material[..end].encode_utf16().count(),
                    excerpt: excerpt.clone(),
                    prefix: String::new(),
                    suffix: String::new(),
                    ..Default::default()
                };
                resolve_source(&self.document, &excerpt, Some(&scope))
            });
            return Ok(ResolvedSource {
                lines: Some((first, first + range.end_line - range.start_line)),
                unresolved_text: source.is_none(),
                excerpt,
                source,
            });
        }
        if let Some(image) = image {
            let reference = image.as_str().ok_or_else(|| {
                generation_error("INVALID_IMAGE_REF", "imageRef 必须是图片 ID 或文件名")
            })?;
            let matches: Vec<_> = self
                .image_names
                .iter()
                .enumerate()
                .filter(|(i, name)| {
                    reference == format!("image-{}", i + 1) || reference == name.as_str()
                })
                .collect();
            if matches.len() != 1 {
                return Err(generation_error(
                    "INVALID_IMAGE_REF",
                    "图片引用必须唯一匹配已提供的 ID 或文件名",
                ));
            }
            return Ok(ResolvedSource {
                excerpt: matches[0].1.clone(),
                source: None,
                lines: None,
                unresolved_text: false,
            });
        }
        self.resolve_legacy(
            input,
            item.get("source").and_then(|v| v.as_str()).unwrap_or(""),
        )
    }

    /// 历史逐字摘录入口继续容忍歧义，但不允许伪造来源。
    pub(super) fn resolve_legacy(
        &self,
        _input: &GenerationInput,
        source: &str,
    ) -> Result<ResolvedSource, GenerationCallError> {
        let excerpt = source.trim();
        if excerpt.is_empty() || excerpt.chars().count() > 4_000 {
            return Err(generation_error(
                "INVALID_SOURCE",
                "source 必须是 1-4000 字符的原文摘录或图片来源说明",
            ));
        }
        let mut matches = self.scopes.iter().filter(|s| s.excerpt.contains(excerpt));
        let scope = matches.next();
        let in_text = if self.scopes.is_empty() {
            self.snapshot.contains(excerpt)
        } else {
            scope.is_some()
        };
        if !in_text && !self.image_names.iter().any(|name| excerpt.contains(name)) {
            return Err(generation_error(
                "SOURCE_NOT_FOUND",
                "source 摘录不存在于学习材料",
            ));
        }
        let source = (in_text && matches.next().is_none())
            .then(|| resolve_source(&self.document, excerpt, scope))
            .flatten();
        Ok(ResolvedSource {
            excerpt: excerpt.to_string(),
            lines: in_text
                .then(|| {
                    let start = self.snapshot.find(excerpt)?;
                    if self.snapshot.rfind(excerpt)? != start {
                        return None;
                    }
                    let first = self.snapshot[..start].matches('\n').count();
                    Some((first, first + excerpt.matches('\n').count()))
                })
                .flatten(),
            unresolved_text: in_text && source.is_none(),
            source,
        })
    }
}

/// 保留可识别的原题与选项。普通陈述材料仍由模型拟题，多题时要求缩小来源。
pub(super) fn original_question(excerpt: &str) -> Result<Option<String>, GenerationCallError> {
    use regex::Regex;
    use std::sync::LazyLock;
    static ANSWER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:参考答案|正确答案|答案|解析|答|\banswer)\s*[:：]|【(?:答案|解析)】")
            .unwrap()
    });
    static STEM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:问题|问|题目|question|Q)\s*[:：]|[?？]").unwrap());
    static CHOICE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:[-*+]\s+)?[（(]?[A-HＡ-Ｈ][.．、)）:：]").unwrap());
    // 区分 Q/A 格式的答案与 A、B 并列的选项。
    let has_choices = excerpt.lines().any(|line| {
        let line = line.trim();
        CHOICE.is_match(line) && line.contains(['B', 'Ｂ'])
    });
    let mut question = Vec::new();
    let mut previous = None;
    for line in excerpt.lines() {
        let line = line.trim();
        if !has_choices && (line.starts_with("A:") || line.starts_with("A：")) {
            break;
        }
        let answer = ANSWER.find(line);
        let text = line[..answer.map_or(line.len(), |m| m.start())].trim_end();
        if CHOICE.is_match(text) {
            if question.is_empty() {
                if let Some(stem) = previous {
                    question.push(stem);
                }
            }
            if !question.is_empty() {
                question.push(text);
            }
        } else if STEM.is_match(text) {
            if !question.is_empty() {
                return Err(generation_error(
                    "AMBIGUOUS_QUESTION",
                    "请为每道原题分别指定来源范围",
                ));
            }
            question.push(text);
        }
        if answer.is_some() {
            break;
        }
        if !text.is_empty() {
            previous = Some(text);
        }
    }
    Ok((!question.is_empty()).then(|| question.join("\n")))
}

/// 编号只用于引用；JSON 字符串保留缩进、空行和 CRLF，不把编号混入摘录。
pub(super) fn numbered_generation_material(input: &GenerationInput) -> String {
    let lines: Vec<_> = input
        .source_text
        .split('\n')
        .enumerate()
        .map(|(i, text)| serde_json::json!({"number":i+1,"text":text}))
        .collect();
    let images: Vec<_> = input
        .images
        .iter()
        .enumerate()
        .map(|(i, image)| serde_json::json!({"imageId":format!("image-{}", i+1),"name":image.name}))
        .collect();
    serde_json::json!({"lines":lines,"images":images}).to_string()
}
