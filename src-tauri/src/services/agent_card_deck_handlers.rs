//! Agent 独立卡组（.qdeck）工具处理器：创建与更新问答/填空卡组。
//!
//! 契约与单词组完全对称：模型只提交结构化卡片字段，页 id 由后端生成或沿用，
//! 写盘后自动同步检索索引与复习卡片，并留下可撤销的 change 记录。

use serde_json::{json, Value};

use super::{block, ToolContext, ToolOutcome};
use crate::{
    card_deck, error::CommandError, services::agent_ports::AgentFuture,
    vaultfs::documents::DocumentKind,
};

/// 单次提交卡组的最大卡片数：与单词组工具一致，防止单次过大输出拖垮上下文。
const CARD_DECK_PAGE_LIMIT: usize = 50;
/// 允许出现在卡组卡片对象里的全部字段名。
const CARD_DECK_PAGE_FIELDS: [&str; 5] = ["kind", "front", "back", "detail", "rubric"];

/// 独立卡组工具的卡片数组 Schema，供注册表声明。
pub(super) fn card_deck_entries_schema() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": CARD_DECK_PAGE_LIMIT,
        "items": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["qa", "cloze"] },
                "front": { "type": "string" },
                "back": { "type": "string" },
                "detail": { "type": "string" },
                "rubric": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["kind", "front"],
            "additionalProperties": false
        }
    })
}

/// 卡组创建同步占位（仅用于满足注册表结构）。
pub(super) fn create_card_deck_sync(
    _: &ToolContext<'_>,
    _: &Value,
) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("独立卡组创建必须异步执行"))
}

/// 创建独立卡组（.qdeck）：确认无同名文件，按结构化条目构造文档、写盘并物化卡片。
pub(super) fn create_card_deck<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let path = required_string(args, "path");
        scoped(context.scope, path)?;
        context.write_scope.check_create(path)?;
        ensure_card_deck_path(path)?;
        let entries = parse_entries(args)?;
        if context.word_groups.load(path).await?.is_some() {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "同名卡组已存在，请改用 update_card_deck",
            ));
        }
        let document = card_deck::build_document(None, &entries)?;
        write_card_deck(context, path, &document, None).await
    })
}

/// 卡组更新同步占位（仅用于满足注册表结构）。
pub(super) fn update_card_deck_sync(
    _: &ToolContext<'_>,
    _: &Value,
) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("独立卡组更新必须异步执行"))
}

/// 更新独立卡组：必须提交刚读取的 hash；按 (kind, front) 沿用旧页 id 保住复习历史。
pub(super) fn update_card_deck<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let path = required_string(args, "path");
        scoped(context.scope, path)?;
        context.write_scope.check_edit(path)?;
        ensure_card_deck_path(path)?;
        let expected = required_string(args, "expectedHash");
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        let (update, content) = crate::structured_update::parse(args, "cards")?;
        let entries = parse_entries(&content)?;
        let existing = match context.word_groups.load(path).await? {
            Some(content) => {
                if args["missingCardPolicy"] == "delete" {
                    super::confirmation::check_source(&content, expected)?;
                }
                card_deck::parse(&content)?
            }
            None => {
                return Err(CommandError::new(
                    "CARD_DECK_NOT_FOUND",
                    "独立卡组不存在，请先用 create_card_deck 创建",
                ))
            }
        };
        let document = card_deck::update_document(Some(&existing), &entries, &update)?;
        if args["missingCardPolicy"] == "delete" {
            super::confirmation::pages(context, path, &existing.cards, &document.cards, |page| {
                (&page.id, page.trashed, &page.front)
            })
            .await?;
        }
        write_card_deck(context, path, &document, Some(expected)).await
    })
}

/// 写入独立卡组：领域构造 → 原子写盘（含可撤销记录）→ 同步索引与卡片。
async fn write_card_deck(
    context: &ToolContext<'_>,
    path: &str,
    document: &card_deck::CardDeckDocument,
    expected: Option<&str>,
) -> Result<ToolOutcome, CommandError> {
    let content = card_deck::serialize(document)?;
    let change = context
        .repository
        .change(context.operation, path, &content, expected)?;
    context.word_groups.sync(path, &content).await?;
    let data = json!({
        "changeId": change.id,
        "path": change.path,
        "state": change.state,
        "afterHash": change.after_hash,
        "pages": document.cards.len(),
        "cards": document
            .cards
            .iter()
            .filter(|page| card_deck::card_fields(page).is_some())
            .count(),
    });
    Ok(ToolOutcome {
        value: data.clone(),
        message: Some(block("change", "卡组改动", data)),
        pause: false,
        generation: None,
        images: Vec::new(),
    })
}

/// 校验路径必须以 .qdeck 结尾。
fn ensure_card_deck_path(path: &str) -> Result<(), CommandError> {
    if DocumentKind::of_path(path) != Some(DocumentKind::CardDeck) {
        return Err(CommandError::new(
            "CARD_DECK_PATH_INVALID",
            "独立卡组路径必须以 .qdeck 结尾",
        ));
    }
    Ok(())
}

/// 解析 cards 数组并校验全部字段与类型。
fn parse_entries(args: &Value) -> Result<Vec<card_deck::CardDeckEntry>, CommandError> {
    let items = args["cards"]
        .as_array()
        .ok_or_else(|| CommandError::new("CARD_DECK_INVALID", "cards 必须是数组"))?;
    if items.is_empty() {
        return Err(CommandError::new(
            "CARD_DECK_INVALID",
            "卡组至少需要一张卡片",
        ));
    }
    if items.len() > CARD_DECK_PAGE_LIMIT {
        return Err(CommandError::new(
            "CARD_DECK_INVALID",
            format!("单次最多提交 {CARD_DECK_PAGE_LIMIT} 张卡片，请分批写入"),
        ));
    }
    let mut entries = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let object = item.as_object().ok_or_else(|| {
            CommandError::new(
                "CARD_DECK_INVALID",
                format!("卡组第 {} 张不是对象", index + 1),
            )
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !CARD_DECK_PAGE_FIELDS.contains(&key.as_str()))
        {
            return Err(CommandError::new(
                "CARD_DECK_INVALID",
                format!("卡组第 {} 张包含未知字段 {key}", index + 1),
            ));
        }
        let kind = read_optional_string(object, "kind", index)?;
        let front = read_optional_string(object, "front", index)?;
        let back = read_optional_string(object, "back", index)?;
        let detail = read_optional_string(object, "detail", index)?;
        let rubric = read_optional_string_list(object, "rubric", index)?;
        entries.push(card_deck::CardDeckEntry {
            kind,
            front,
            back,
            detail,
            rubric,
        });
    }
    Ok(entries)
}

/// 读取对象中允许为空的字符串字段。
fn read_optional_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
    index: usize,
) -> Result<String, CommandError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(CommandError::new(
            "CARD_DECK_INVALID",
            format!("卡组第 {} 张的 {key} 必须是字符串", index + 1),
        )),
    }
}

/// 读取对象中允许为空的字符串数组字段（采分点）。
fn read_optional_string_list(
    object: &serde_json::Map<String, Value>,
    key: &str,
    index: usize,
) -> Result<Vec<String>, CommandError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    CommandError::new(
                        "CARD_DECK_INVALID",
                        format!("卡组第 {} 张的 {key} 元素必须是字符串", index + 1),
                    )
                })
            })
            .collect(),
        Some(_) => Err(CommandError::new(
            "CARD_DECK_INVALID",
            format!("卡组第 {} 张的 {key} 必须是字符串数组", index + 1),
        )),
    }
}

/// 校验目标路径是否在会话允许资料范围内（空范围表示整库开放）。
fn scoped(scope: &[String], path: &str) -> Result<(), CommandError> {
    if !scope.is_empty() && !scope.iter().any(|allowed| allowed == path) {
        return Err(CommandError::new(
            "AGENT_SCOPE_DENIED",
            "目标路径不在当前学习资料范围内",
        ));
    }
    Ok(())
}

/// 读取必填字符串参数。
fn required_string<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}
