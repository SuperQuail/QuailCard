//! 独立卡组（.qdeck）文件的纯领域模型：解析、校验与卡片字段映射。
//!
//! 契约与单词组（.qword）完全对称：不依赖 Markdown 笔记，formatVersion 当前为 1，
//! 高于 1 拒绝（版本熔断）；读容忍（缺字段取默认、未知字段忽略）、写完整。
//! 支持问答卡（qa，可带采分点 rubric）与挖空填空卡（cloze，用 {{c1::关键词}} 标记）。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::CommandError;

/// 当前应用支持的卡组文件格式版本。
pub(crate) const FORMAT_VERSION: u64 = 1;

/// 单个卡组最多允许的卡片数：防止异常文件拖垮索引与卡片同步。
pub(crate) const MAX_PAGES: usize = 5000;

/// 页面 id 的最大字符数；id 即卡片 id，长度与字符集都必须受控。
pub(crate) const MAX_ID_CHARS: usize = 64;

/// 题干/正面的最大字符数。
pub(crate) const MAX_FRONT_CHARS: usize = 2000;

/// 答案/解析的最大字符数。
pub(crate) const MAX_BACK_CHARS: usize = 8000;

/// 备注/来源说明的最大字符数。
pub(crate) const MAX_DETAIL_CHARS: usize = 500;

/// 单张卡片最多允许的采分点数。
pub(crate) const MAX_RUBRIC_ITEMS: usize = 20;

/// 单条采分点的最大字符数。
pub(crate) const MAX_RUBRIC_CHARS: usize = 300;

/// 独立卡组文件的完整内容；cards 的顺序即页面顺序。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct CardDeckDocument {
    /// 文件格式版本；缺失按当前版本读取。
    #[serde(default = "current_format_version")]
    pub(crate) format_version: u64,
    /// 全部卡片页；允许空数组（空组只显示提示，不产生卡片）。
    pub(crate) cards: Vec<DeckCardPage>,
}

impl Default for CardDeckDocument {
    /// 容错读取与新建共用的骨架：当前版本、无页面。
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            cards: Vec::new(),
        }
    }
}

/// 单个卡组页面；缺字段取默认、未知字段忽略。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct DeckCardPage {
    /// 页面与卡片的全局唯一标识：1–64 个 ASCII 字母/数字/-/_。
    pub(crate) id: String,
    #[serde(default, skip_serializing_if = "crate::structured_update::is_false")]
    pub(crate) archived: bool,
    #[serde(default, skip_serializing_if = "crate::structured_update::is_false")]
    pub(crate) trashed: bool,
    /// 卡片类型：qa（问答）或 cloze（挖空填空）。
    #[serde(default = "default_page_kind")]
    pub(crate) kind: String,
    /// 正面：问答卡为问题，挖空卡为含 `{{c1::...}}` 的题干。
    pub(crate) front: String,
    /// 背面：问答卡为参考答案（必填），挖空卡为补充解析（可选）。
    pub(crate) back: String,
    /// 备注或来源说明（可选）。
    pub(crate) detail: String,
    /// 问答卡 AI 判定采分点（可选）。
    pub(crate) rubric: Vec<String>,
}

impl Default for DeckCardPage {
    /// 默认问答草稿页。
    fn default() -> Self {
        Self {
            id: String::new(),
            archived: false,
            trashed: false,
            kind: default_page_kind(),
            front: String::new(),
            back: String::new(),
            detail: String::new(),
            rubric: Vec::new(),
        }
    }
}

/// Agent 提交的一张卡组条目：不含 id，id 由后端生成或按题干沿用旧值。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CardDeckEntry {
    pub(crate) kind: String,
    pub(crate) front: String,
    pub(crate) back: String,
    pub(crate) detail: String,
    pub(crate) rubric: Vec<String>,
}

/// 完整页的卡片字段映射，供存储层物化为可复习卡片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeckCardFields {
    pub(crate) kind: String,
    pub(crate) front: String,
    pub(crate) back: String,
    pub(crate) detail: String,
    pub(crate) rubric: Vec<String>,
}

/// 返回当前格式版本。
fn current_format_version() -> u64 {
    FORMAT_VERSION
}

/// 返回默认卡片类型（问答卡）。
fn default_page_kind() -> String {
    "qa".to_string()
}

/// 判断卡片类型是否为卡组支持的合法类型。
pub(crate) fn is_supported_kind(kind: &str) -> bool {
    matches!(kind, "qa" | "cloze")
}

/// 判断挖空题干是否包含至少一个非空 `{{...}}` 挖空片段。
pub(crate) fn has_cloze_blank(text: &str) -> bool {
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            return false;
        };
        let inner = after_open[..close].trim();
        let answer = if let Some(first_sep) = inner.find("::") {
            let prefix = &inner[..first_sep];
            let tail = &inner[first_sep + 2..];
            // 形如 c1::答案 或 c1::答案::提示 时剥离组号前缀。
            if prefix
                .strip_prefix('c')
                .or_else(|| prefix.strip_prefix('C'))
                .is_some_and(|digits| {
                    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
                })
            {
                tail.split("::").next().unwrap_or("").trim()
            } else {
                prefix.trim()
            }
        } else {
            inner
        };
        if !answer.is_empty() {
            return true;
        }
        rest = &after_open[close + 2..];
    }
    false
}

/// 解析并校验卡组文件内容：先做版本熔断，再读容忍反序列化与字段校验。
pub(crate) fn parse(content: &str) -> Result<CardDeckDocument, CommandError> {
    let value: serde_json::Value = serde_json::from_str(content).map_err(|error| {
        eprintln!("CARD_DECK_PARSE_ERROR(detail): {error}");
        CommandError::new("CARD_DECK_INVALID", "卡组文件不是有效的 JSON")
    })?;
    let version = match value.get("formatVersion") {
        None | Some(serde_json::Value::Null) => FORMAT_VERSION,
        Some(version) => version.as_u64().ok_or_else(|| {
            CommandError::new("CARD_DECK_INVALID", "卡组文件的 formatVersion 必须是整数")
        })?,
    };
    if version > FORMAT_VERSION {
        return Err(CommandError::new(
            "CARD_DECK_FORMAT_NEWER",
            "卡组文件由更新版本的 QuailCard 创建，请先升级应用",
        ));
    }
    let document: CardDeckDocument = serde_json::from_value(value).map_err(|error| {
        eprintln!("CARD_DECK_DESERIALIZE_ERROR(detail): {error}");
        CommandError::new("CARD_DECK_INVALID", "卡组内容格式不正确")
    })?;
    validate(&document)?;
    Ok(document)
}

/// 构造新建卡组的初始文档：1 张空问答草稿页 + uuid v7 id。
pub(crate) fn initial_document() -> CardDeckDocument {
    CardDeckDocument {
        format_version: FORMAT_VERSION,
        cards: vec![DeckCardPage {
            id: new_id(),
            ..DeckCardPage::default()
        }],
    }
}

/// 生成新的页面 id。
pub(crate) fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// 创建及兼容更新默认保留所有未提交页。
pub(crate) fn build_document(
    existing: Option<&CardDeckDocument>,
    entries: &[CardDeckEntry],
) -> Result<CardDeckDocument, CommandError> {
    update_document(existing, entries, &Default::default())
}

/// 显式身份优先，兼容匹配只消费尚未分配的旧页；保留旧页的生命周期标记。
pub(crate) fn update_document(
    existing: Option<&CardDeckDocument>,
    entries: &[CardDeckEntry],
    update: &crate::structured_update::Update,
) -> Result<CardDeckDocument, CommandError> {
    let previous = existing.map_or(&[][..], |doc| doc.cards.as_slice());
    let mut reused = update.reserve(previous.iter().map(|page| page.id.as_str()))?;
    let mut pages = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let kind = entry.kind.trim().to_lowercase();
        let kind = if kind.is_empty() {
            "qa".to_string()
        } else {
            kind
        };
        if !is_supported_kind(&kind) {
            return Err(page_error(index, "的卡片类型必须是 qa 或 cloze"));
        }
        let front = entry.front.trim().to_string();
        if front.is_empty() {
            return Err(page_error(index, "缺少正面题干"));
        }
        let back = entry.back.trim().to_string();
        if kind == "qa" && back.is_empty() {
            return Err(page_error(index, "的问答卡缺少参考答案"));
        }
        if kind == "cloze" && !has_cloze_blank(&front) {
            return Err(page_error(
                index,
                "的填空卡至少需要一处 {{c1::关键词}} 填空",
            ));
        }
        let old = match update.id(index) {
            Some(id) => previous.iter().find(|page| page.id == id),
            None => {
                let key = front.to_lowercase();
                previous.iter().find(|page| {
                    !reused.contains(&page.id)
                        && page.kind == kind
                        && page.front.trim().to_lowercase() == key
                })
            }
        };
        let id = old.map_or_else(new_id, |page| page.id.clone());
        reused.insert(id.clone());
        let rubric = entry
            .rubric
            .iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect();
        pages.push(DeckCardPage {
            id,
            archived: old.is_some_and(|page| page.archived),
            trashed: old.is_some_and(|page| page.trashed),
            kind,
            front,
            back,
            detail: entry.detail.trim().to_string(),
            rubric,
        });
    }
    for page in previous.iter().filter(|page| !reused.contains(&page.id)) {
        let mut kept = page.clone();
        update.mark_missing(&mut kept.archived, &mut kept.trashed);
        pages.push(kept);
    }
    let document = CardDeckDocument {
        format_version: FORMAT_VERSION,
        cards: pages,
    };
    validate(&document)?;
    Ok(document)
}

/// 序列化为 2 空格缩进的磁盘 JSON 格式（末尾换行）。
pub(crate) fn serialize(document: &CardDeckDocument) -> Result<String, CommandError> {
    let mut text = serde_json::to_string_pretty(document).map_err(|error| {
        eprintln!("CARD_DECK_SERIALIZE_ERROR(detail): {error}");
        CommandError::new("CARD_DECK_INVALID", "卡组内容序列化失败")
    })?;
    text.push('\n');
    Ok(text)
}

/// 判断页面是否完整并产出物化卡片字段；草稿页返回 None（不新建也不删已有卡片）。
pub(crate) fn card_fields(page: &DeckCardPage) -> Option<DeckCardFields> {
    let kind = page.kind.trim();
    let front = page.front.trim();
    let back = page.back.trim();
    if !is_supported_kind(kind) || front.is_empty() {
        return None;
    }
    if kind == "qa" && back.is_empty() {
        return None;
    }
    if kind == "cloze" && !has_cloze_blank(front) {
        return None;
    }
    Some(DeckCardFields {
        kind: kind.to_string(),
        front: front.to_string(),
        back: back.to_string(),
        detail: page.detail.trim().to_string(),
        rubric: page
            .rubric
            .iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect(),
    })
}

/// 派生全文搜索文本：由题干、答案、备注与采分点拼接。
pub(crate) fn search_text(document: &CardDeckDocument) -> String {
    let mut text = String::new();
    for page in &document.cards {
        for field in [&page.front, &page.back, &page.detail] {
            let trimmed = field.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(trimmed);
        }
        for point in &page.rubric {
            let trimmed = point.trim();
            if !trimmed.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(trimmed);
            }
        }
    }
    text
}

/// 校验文档结构约束。
fn validate(document: &CardDeckDocument) -> Result<(), CommandError> {
    if document.cards.len() > MAX_PAGES {
        return Err(CommandError::new(
            "CARD_DECK_INVALID",
            format!("卡组最多 {MAX_PAGES} 张卡片"),
        ));
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(document.cards.len());
    for (index, page) in document.cards.iter().enumerate() {
        if !valid_id(&page.id) {
            return Err(page_error(index, "的 id 不合法"));
        }
        if !seen.insert(page.id.as_str()) {
            return Err(page_error(index, "的 id 与前面的卡片重复"));
        }
        if !is_supported_kind(page.kind.trim()) {
            return Err(page_error(index, "的类型必须是 qa 或 cloze"));
        }
        if page.front.chars().count() > MAX_FRONT_CHARS {
            return Err(page_error(
                index,
                &format!("的正面超过 {MAX_FRONT_CHARS} 个字符"),
            ));
        }
        if page.back.chars().count() > MAX_BACK_CHARS {
            return Err(page_error(
                index,
                &format!("的背面超过 {MAX_BACK_CHARS} 个字符"),
            ));
        }
        if page.detail.chars().count() > MAX_DETAIL_CHARS {
            return Err(page_error(
                index,
                &format!("的说明超过 {MAX_DETAIL_CHARS} 个字符"),
            ));
        }
        if page.rubric.len() > MAX_RUBRIC_ITEMS {
            return Err(page_error(
                index,
                &format!("的采分点超过 {MAX_RUBRIC_ITEMS} 条"),
            ));
        }
        if page
            .rubric
            .iter()
            .any(|point| point.chars().count() > MAX_RUBRIC_CHARS)
        {
            return Err(page_error(
                index,
                &format!("存在超过 {MAX_RUBRIC_CHARS} 个字符的采分点"),
            ));
        }
    }
    Ok(())
}

/// 校验页面 id 合法性。
fn valid_id(id: &str) -> bool {
    let length = id.chars().count();
    (1..=MAX_ID_CHARS).contains(&length)
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

/// 构造带 1 起始序号的安全校验错误。
fn page_error(index: usize, reason: &str) -> CommandError {
    CommandError::new(
        "CARD_DECK_INVALID",
        format!("卡组第 {} 张{reason}", index + 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 识别标准挖空与带提示挖空，拒绝空挖空。
    fn detects_valid_cloze_blanks() {
        assert!(has_cloze_blank("TCP 三次握手建立在 {{c1::全双工}} 通道上"));
        assert!(has_cloze_blank(
            "{{c1::MVCC::多版本并发控制}} 通过 ReadView 实现"
        ));
        assert!(has_cloze_blank("简写 {{关键词}} 也合法"));
        assert!(!has_cloze_blank("没有挖空的普通句子"));
        assert!(!has_cloze_blank("空挖空 {{c1::   }} 不合法"));
    }

    #[test]
    /// 读容忍未知字段与缺省字段，高版本立即触发版本熔断。
    fn parses_tolerantly_and_rejects_newer_version() {
        let doc = parse(r#"{"cards":[{"id":"c1","front":"Q","back":"A","unknown":123}]}"#)
            .expect("应兼容缺省字段与未知字段");
        assert_eq!(doc.format_version, FORMAT_VERSION);
        assert_eq!(doc.cards[0].kind, "qa");

        let err = parse(r#"{"formatVersion":99,"cards":[]}"#).unwrap_err();
        assert_eq!(err.code, "CARD_DECK_FORMAT_NEWER");
    }

    #[test]
    /// 更新卡组时按 (kind, front) 沿用旧页 id 保住复习历史。
    fn build_document_reuses_ids_by_kind_and_front() {
        let first = build_document(
            None,
            &[
                CardDeckEntry {
                    kind: "qa".into(),
                    front: "什么是 MVCC？".into(),
                    back: "多版本并发控制".into(),
                    detail: String::new(),
                    rubric: vec!["ReadView".into(), "UndoLog".into()],
                },
                CardDeckEntry {
                    kind: "cloze".into(),
                    front: "Redis 持久化包含 {{c1::RDB}} 与 {{c2::AOF}}".into(),
                    back: String::new(),
                    detail: String::new(),
                    rubric: vec![],
                },
            ],
        )
        .expect("首次构建失败");

        let updated = build_document(
            Some(&first),
            &[CardDeckEntry {
                kind: "qa".into(),
                front: "什么是 MVCC？".into(),
                back: "补充更详细答案".into(),
                detail: "MySQL".into(),
                rubric: vec!["ReadView".into()],
            }],
        )
        .expect("更新构建失败");

        assert_eq!(updated.cards[0].id, first.cards[0].id);
        assert_eq!(updated.cards[0].back, "补充更详细答案");
    }
}
