//! 调用方负责同义扩展和语义复核。这里只比较字面特征，不推断词义或写入索引。
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;

pub(super) struct Query(Vec<Term>);

struct Term {
    original: String,
    normalized: String,
    tokens: HashSet<String>,
}

#[derive(Serialize)]
pub(super) struct Hit<'a> {
    pub(super) score: usize,
    field: &'static str,
    term: &'a str,
    method: &'static str,
    overlap: usize,
    tokens: usize,
}

impl Query {
    /// 预先处理有限的扩展词，重复别名不会累加分数，纯标点不能命中。
    pub(super) fn new(args: &Value) -> Self {
        let terms = std::iter::once(&args["query"])
            .chain(args["relatedTerms"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .filter_map(|text| {
                let original = text.trim().to_owned();
                let (normalized, tokens) = features(&original);
                (!tokens.is_empty()).then_some(Term {
                    original,
                    normalized,
                    tokens,
                })
            })
            .collect();
        Self(terms)
    }

    /// 每张卡只取最强证据，长解析和重复采分点不会靠出现次数挤掉题干命中。
    pub(super) fn best<'a, 'b>(
        &'a self,
        fields: impl Iterator<Item = (&'static str, &'b str)>,
    ) -> Option<Hit<'a>> {
        if self.0.is_empty() {
            return None;
        }
        let mut best = None;
        for (field, text) in fields {
            let weight = match field {
                "front" => 100,
                "back" => 90,
                "rubric" => 85,
                _ => 70,
            };
            let (normalized, tokens) = features(text);
            for term in &self.0 {
                let count = term.tokens.len();
                let overlap = term.tokens.intersection(&tokens).count();
                let (method, strength) = if normalized.contains(&term.normalized) {
                    ("phrase", 100)
                } else {
                    // 至少两个不同特征且覆盖六成，Dice 系数再排除长文中的零散重合。
                    let sum = count + tokens.len();
                    if overlap < 2 || overlap * 5 < count * 3 || overlap * 4 < sum {
                        continue;
                    }
                    ("overlap", 160 * overlap / sum)
                };
                let score = strength * weight / 100;
                if best.as_ref().is_none_or(|hit: &Hit| score > hit.score) {
                    best = Some(Hit {
                        score,
                        field,
                        term: &term.original,
                        method,
                        overlap,
                        tokens: count,
                    });
                }
            }
        }
        best
    }
}

/// 中文使用相邻双字，拉丁缩写按完整词匹配。词边界保留在短语中，避免 JVM 命中 JVMCI。
fn features(text: &str) -> (String, HashSet<String>) {
    let lower = text.to_lowercase();
    let mut normalized = String::new();
    let mut tokens = HashSet::new();
    let mut previous = None;
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_alphanumeric() {
            let mut word = String::from(c);
            while let Some(next) = chars.next_if(char::is_ascii_alphanumeric) {
                word.push(next);
            }
            normalized.push(' ');
            normalized.push_str(&word);
            normalized.push(' ');
            if word.len() >= 2 {
                tokens.insert(word);
            }
            previous = None;
        } else if c.is_alphanumeric() {
            normalized.push(c);
            if let Some(prev) = previous {
                let pair = format!("{prev}{c}");
                if !matches!(
                    pair.as_str(),
                    "如何"
                        | "什么"
                        | "怎么"
                        | "为何"
                        | "哪些"
                        | "请问"
                        | "简述"
                        | "解释"
                        | "区别"
                        | "作用"
                        | "原理"
                        | "是什"
                        | "为什"
                ) {
                    tokens.insert(pair);
                }
            }
            previous = Some(c);
        } else if !c.is_whitespace() {
            previous = None;
        }
    }
    (normalized, tokens)
}
