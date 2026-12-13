//! 原始记录只借用快照。扫描超长记录时不重复序列化剩余后缀。
use super::{estimate, CommandError};
use serde_json::json;
use std::collections::VecDeque;

pub(super) enum Batch<'a> {
    Records(Vec<(usize, &'a str)>),
    Fragment {
        record: usize,
        offset: usize,
        text: &'a str,
    },
}

/// 计入数组、分隔符与每项取整误差，超大单项留给各阶段单独处理。
pub(super) fn pack<T>(
    items: impl IntoIterator<Item = T>,
    budget: u64,
    cost: impl Fn(&T) -> u64,
) -> VecDeque<Vec<T>> {
    let mut groups = VecDeque::new();
    let mut current = Vec::new();
    let mut used = 2;
    for item in items {
        let size = cost(&item) + 1;
        if !current.is_empty() && used + size > budget {
            groups.push_back(std::mem::take(&mut current));
            used = 2;
        }
        current.push(item);
        used += size;
    }
    if !current.is_empty() {
        groups.push_back(current);
    }
    groups
}

/// 优先保留完整问答，只有单条独占窗口仍放不下时才切片。
pub(super) fn plan(records: &[String], budget: u64) -> Result<VecDeque<Batch<'_>>, CommandError> {
    let items = records.iter().enumerate().map(|(i, s)| (i, s.as_str()));
    let mut queue = VecDeque::new();
    for group in pack(items, budget, |(_, s)| estimate(s)) {
        let (record, text) = group[0];
        if group.len() == 1 && estimate(text) + 3 > budget {
            let mut offset = 0;
            while offset < text.len() {
                let rest = &text[offset..];
                let len = boundary(rest, budget.saturating_sub(32), rest.len());
                if len == 0 {
                    return Err(too_small());
                }
                queue.push_back(Batch::Fragment {
                    record,
                    offset,
                    text: &rest[..len],
                });
                offset += len;
            }
        } else {
            queue.push_back(Batch::Records(group));
        }
    }
    Ok(queue)
}

/// 按四分之一 token 累加 JSON 字符串转义成本，优先选后半段段落边界。
fn boundary(text: &str, tokens: u64, bytes: usize) -> usize {
    let mut units = 0u64;
    let mut end = 0;
    let mut paragraph = 0;
    let mut sentence = 0;
    for (i, c) in text.char_indices() {
        units += match c {
            '"' | '\\' => 2,
            '\0'..='\u{1f}' => 6,
            c if c.is_ascii() => 1,
            _ => 4,
        };
        if units > tokens.saturating_mul(4) || i + c.len_utf8() > bytes {
            break;
        }
        end = i + c.len_utf8();
        if c == '\n' || (c == 'n' && text[..i].ends_with('\\')) {
            paragraph = end;
        } else if c.is_whitespace() || matches!(c, '。' | '！' | '？' | '.' | '；') {
            sentence = end;
        }
    }
    if end == text.len() {
        return end;
    }
    [paragraph, sentence, end]
        .into_iter()
        .find(|n| *n > end / 2)
        .unwrap_or(end)
}

/// 明确拒绝装不下指令与有效片段的窗口，避免空请求或无限切分。
pub(super) fn too_small() -> CommandError {
    CommandError::new(
        "CONTEXT_WINDOW_EXCEEDED",
        "模型窗口不足以整理学习片段，请调整模型或输出预留",
    )
}

impl<'a> Batch<'a> {
    /// 外层始终为合法 JSON 数组，切片的原始文本可按字节偏移无损复原。
    pub(super) fn input(&self) -> String {
        match self {
            Self::Records(items) => format!(
                "[{}]",
                items.iter().map(|(_, s)| *s).collect::<Vec<_>>().join(",")
            ),
            Self::Fragment {
                record,
                offset,
                text,
            } => json!([{"record":record,"offset":offset,"fragment":text}]).to_string(),
        }
    }

    /// 供应商拒绝时先二分记录，再二分单条。过短片段继续拆分已不能保留语义。
    pub(super) fn split(self, budget: u64) -> Option<(Self, Self)> {
        let (record, offset, text) = match self {
            Self::Records(mut items) if items.len() > 1 => {
                let right = items.split_off(items.len() / 2);
                return Some((Self::Records(items), Self::Records(right)));
            }
            Self::Records(items) => (items[0].0, 0, items[0].1),
            Self::Fragment {
                record,
                offset,
                text,
            } => (record, offset, text),
        };
        if estimate(text) < 32 {
            return None;
        }
        let cut = boundary(text, budget.saturating_sub(32), text.len() / 2);
        if cut == 0 {
            return None;
        }
        let (left, right) = text.split_at(cut);
        Some((
            Self::Fragment {
                record,
                offset,
                text: left,
            },
            Self::Fragment {
                record,
                offset: offset + cut,
                text: right,
            },
        ))
    }
}
