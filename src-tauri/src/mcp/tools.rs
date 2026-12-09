//! MCP 工具注册表与文档读写处理器（笔记 / 单词组 / 独立卡组）。
//!
//! 采用与内置 Agent 相同的注册表驱动模式（开闭原则）：声明与执行器同源，
//! 新增工具只需向注册表追加条目，不在分发层堆叠按名称分支。

use serde_json::{json, Value};

use super::{
    generation::GenerationStore,
    ports::{McpFuture, McpHost},
    tools_learning, tools_vault,
};
use crate::{
    ai::tools::{
        spec::{ToolEffect, ToolSpec},
        validate::validate_arguments,
    },
    card_deck,
    error::CommandError,
    vaultfs::documents::DocumentKind,
    word_group,
};

/// 单次分页读取笔记的默认行数，控制上下文体积避免一次打爆窗口。
const DEFAULT_READ_LINE_LIMIT: usize = 200;
/// 单次分页读取笔记的最大行数，与内置 Agent 保持一致。
const READ_LINE_LIMIT: usize = 2_000;
/// 按字符预算截断时的最小/最大合法范围。
const MIN_READ_MAX_CHARS: usize = 200;
const MAX_READ_MAX_CHARS: usize = 100_000;
/// 单词组 / 独立卡组单次提交页数上限。
const STRUCTURED_PAGE_LIMIT: usize = 50;
/// 单词组允许字段。
const WORD_GROUP_FIELDS: [&str; 4] = ["word", "phonetic", "meaning", "example"];
/// 独立卡组允许字段。
const CARD_DECK_FIELDS: [&str; 5] = ["kind", "front", "back", "detail", "rubric"];

/// MCP 工具返回中的单张视觉图片块（如 `video_shot` 抽取的画面）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct McpToolImage {
    pub(crate) mime_type: String,
    pub(crate) data_base64: String,
}

/// 单个 MCP 工具的执行结果。
#[derive(Debug, Default)]
pub(crate) struct McpToolOutput {
    pub(crate) value: Value,
    pub(crate) images: Vec<McpToolImage>,
}

/// MCP 工具行为提示（客户端据此展示只读 / 破坏性标签）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolAnnotations {
    pub(crate) read_only: bool,
    pub(crate) destructive: bool,
    pub(crate) idempotent: bool,
    pub(crate) open_world: bool,
}

impl ToolAnnotations {
    /// 只读查询工具默认注解。
    pub(crate) const fn read_only() -> Self {
        Self {
            read_only: true,
            destructive: false,
            idempotent: true,
            open_world: false,
        }
    }

    /// 本地写入工具默认注解（带乐观锁或创建防覆盖）。
    pub(crate) const fn local_write() -> Self {
        Self {
            read_only: false,
            destructive: false,
            idempotent: false,
            open_world: false,
        }
    }

    /// 不可撤销删除类工具注解。
    pub(crate) const fn destructive() -> Self {
        Self {
            read_only: false,
            destructive: true,
            idempotent: false,
            open_world: false,
        }
    }

    /// 需要访问外网（如 B 站视频）的工具注解。
    pub(crate) const fn external_video(writes: bool) -> Self {
        Self {
            read_only: !writes,
            destructive: false,
            idempotent: false,
            open_world: true,
        }
    }
}

/// 工具执行上下文：持有宿主端口与拆卡会话表。
pub(crate) struct McpToolContext<'a> {
    pub(crate) host: &'a dyn McpHost,
    pub(crate) generation: &'a GenerationStore,
}

/// 统一异步工具处理器签名。
pub(crate) type McpToolHandler =
    for<'a, 'b> fn(&'a McpToolContext<'b>, &'a Value) -> McpFuture<'a, McpToolOutput>;

/// 单个注册工具条目。
pub(crate) struct McpToolEntry {
    pub(crate) spec: ToolSpec,
    pub(crate) annotations: ToolAnnotations,
    pub(crate) handler: McpToolHandler,
}

/// 构造单个封闭 Schema 的工具注册条目。
pub(crate) fn entry(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
    effect: ToolEffect,
    annotations: ToolAnnotations,
    handler: McpToolHandler,
) -> McpToolEntry {
    McpToolEntry {
        spec: ToolSpec {
            name,
            description,
            schema: json!({
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }),
            effect,
        },
        annotations,
        handler,
    }
}

/// 汇总全部 37 个 MCP 工具声明与执行器。
pub(crate) fn registry() -> Vec<McpToolEntry> {
    let mut tools = vec![
        entry(
            "search_notes",
            "按关键词检索当前知识库的笔记、单词组（.qword）与独立卡组（.qdeck）；空关键词列出前 30 篇文档（枚举全库请用 list_notes）",
            json!({"query": {"type": "string", "description": "搜索关键词，留空列出前 30 篇文档"}}),
            &["query"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_search_notes,
        ),
        entry(
            "read_note",
            "按行范围分页读取文档（支持 offset + endLine / limit 与 maxChars 预算，单文件最高 4 MiB；返回总行数、endLine、hasMore、nextOffset 与整篇 SHA-256 hash）。长笔记建议先用 get_note_outline 或 search_in_note 定位行号；结构化词组/卡组推荐用 read_word_group / read_card_deck",
            json!({
                "path": {"type": "string", "description": "文档相对路径（例如 Rust/所有权.md）"},
                "offset": {"type": "integer", "minimum": 1, "description": "可选，1-based 起始行号，默认 1"},
                "endLine": {"type": "integer", "minimum": 1, "description": "可选，1-based 结束行号（包含），可替代 limit"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 2000, "description": "可选，最多读取行数，默认 200，最大 2000"},
                "maxChars": {"type": "integer", "minimum": 200, "maximum": 100000, "description": "可选，字符预算上限，到达后提前截断并返回 nextOffset"},
                "format": {"type": "string", "enum": ["compact", "lines"], "description": "可选，compact（默认，返回 `行号|内容` 紧凑文本，省约 50% Token）或 lines（返回 `{number, text}` 数组）"}
            }),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_read_note,
        ),
        entry(
            "create_note",
            "创建新 Markdown 笔记（.md），不能覆盖同名文件；单词组请用 create_word_group，独立卡组请用 create_card_deck",
            json!({
                "path": {"type": "string", "description": "新 Markdown 笔记相对路径（以 .md 结尾）"},
                "content": {"type": "string", "description": "完整 Markdown 正文"}
            }),
            &["path", "content"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_create_note,
        ),
        entry(
            "edit_note",
            "以完整新正文覆写 Markdown 笔记（.md），必须提交刚读取的 expectedHash；局部修改长笔记推荐改用 patch_note",
            json!({
                "path": {"type": "string", "description": "Markdown 笔记相对路径"},
                "content": {"type": "string", "description": "替换后的完整 Markdown 正文"},
                "expectedHash": {"type": "string", "description": "刚读取到的整篇笔记 SHA-256 哈希"}
            }),
            &["path", "content", "expectedHash"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_edit_note,
        ),
        entry(
            "create_word_group",
            "创建单词组（.qword）：提交结构化词表，后端生成页 id，保存后自动同步索引与听写卡片；不能覆盖同名文件",
            json!({
                "path": {"type": "string", "description": "单词组相对路径（以 .qword 结尾）"},
                "words": word_group_entries_schema()
            }),
            &["path", "words"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_create_word_group,
        ),
        entry(
            "update_word_group",
            "整体覆写单词组（.qword，最多 50 词）：按单词沿用旧页 id 保住复习历史，未出现的页会连同复习记录删除；增量追加或大于 50 词请用 append_word_group",
            json!({
                "path": {"type": "string", "description": "单词组相对路径（以 .qword 结尾）"},
                "words": word_group_entries_schema(),
                "expectedHash": {"type": "string", "description": "刚读取到的文件 SHA-256 哈希"}
            }),
            &["path", "words", "expectedHash"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_update_word_group,
        ),
        entry(
            "create_card_deck",
            "创建独立卡组（.qdeck，不依赖 Markdown 笔记）：提交问答（qa，可带 rubric 采分点）或填空（cloze，用 {{c1::关键词}} 标记）卡片列表，后端生成页 id 并物化复习卡片",
            json!({
                "path": {"type": "string", "description": "独立卡组相对路径（以 .qdeck 结尾）"},
                "cards": card_deck_entries_schema()
            }),
            &["path", "cards"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_create_card_deck,
        ),
        entry(
            "update_card_deck",
            "整体覆写独立卡组（.qdeck，最多 50 张）：按题型与题干沿用旧页 id 保住复习历史，未出现的卡片会连同复习记录删除；增量追加或大于 50 张请用 append_card_deck",
            json!({
                "path": {"type": "string", "description": "独立卡组相对路径（以 .qdeck 结尾）"},
                "cards": card_deck_entries_schema(),
                "expectedHash": {"type": "string", "description": "刚读取到的文件 SHA-256 哈希"}
            }),
            &["path", "cards", "expectedHash"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_update_card_deck,
        ),
    ];
    tools.extend(tools_vault::registry());
    tools.extend(tools_learning::registry());
    tools
}

/// 将注册表序列化为 MCP `tools/list` 响应结构。
pub(crate) fn list_payload(tools: &[McpToolEntry]) -> Value {
    let items: Vec<Value> = tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.spec.name,
                "description": tool.spec.description,
                "inputSchema": tool.spec.schema,
                "annotations": {
                    "readOnlyHint": tool.annotations.read_only,
                    "destructiveHint": tool.annotations.destructive,
                    "idempotentHint": tool.annotations.idempotent,
                    "openWorldHint": tool.annotations.open_world
                }
            })
        })
        .collect();
    json!({ "tools": items })
}

/// 按工具名查找并执行工具；先执行 Schema 结构校验再委托对应处理器。
pub(crate) async fn invoke(
    tools: &[McpToolEntry],
    context: &McpToolContext<'_>,
    name: &str,
    arguments: &Value,
) -> Result<McpToolOutput, ToolInvokeError> {
    let Some(tool) = tools.iter().find(|entry| entry.spec.name == name) else {
        return Err(ToolInvokeError::UnknownTool(name.to_string()));
    };
    if context
        .host
        .vault_root()
        .map_err(ToolInvokeError::Execution)?
        .is_none()
    {
        return Err(ToolInvokeError::Execution(CommandError::new(
            "VAULT_NOT_OPEN",
            "当前未打开知识库，请先在 QuailCard 中选择 Vault 文件夹",
        )));
    }
    validate_arguments(&tool.spec, arguments).map_err(ToolInvokeError::Execution)?;
    (tool.handler)(context, arguments)
        .await
        .map_err(ToolInvokeError::Execution)
}

/// 工具调用错误区分未注册工具（协议参数错）与业务/校验执行失败（MCP `isError: true`）。
pub(crate) enum ToolInvokeError {
    UnknownTool(String),
    Execution(CommandError),
}

/// 读取必填字符串字段，非字符串时返回明确校验错误。
pub(crate) fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, CommandError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::validation(format!("参数 {key} 必须是字符串")))
}

/// 单词组数组 Schema。
pub(super) fn word_group_entries_schema() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": STRUCTURED_PAGE_LIMIT,
        "items": {
            "type": "object",
            "properties": {
                "word": {"type": "string"},
                "phonetic": {"type": "string"},
                "meaning": {"type": "string"},
                "example": {"type": "string"}
            },
            "required": ["word"],
            "additionalProperties": false
        }
    })
}

/// 独立卡组数组 Schema。
pub(super) fn card_deck_entries_schema() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": STRUCTURED_PAGE_LIMIT,
        "items": {
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": ["qa", "cloze"]},
                "front": {"type": "string"},
                "back": {"type": "string"},
                "detail": {"type": "string"},
                "rubric": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["kind", "front"],
            "additionalProperties": false
        }
    })
}

/// 搜索或列出知识库文档。
fn handle_search_notes<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let query = require_str(args, "query")?;
        let value = ctx.host.search_notes(query)?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 按行范围分页读取文档（支持 endLine、maxChars 预算与紧凑格式），附带总行数与整篇 SHA-256 哈希。
fn handle_read_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let offset = match args.get("offset") {
            None | Some(Value::Null) => 1usize,
            Some(value) => value
                .as_u64()
                .filter(|n| *n >= 1)
                .ok_or_else(|| CommandError::validation("offset 必须是正整数"))?
                as usize,
        };
        let end_line_opt = match args.get("endLine") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| CommandError::validation("endLine 必须是正整数"))?
                    as usize,
            ),
        };
        if let Some(end_line) = end_line_opt {
            if end_line < offset {
                return Err(CommandError::validation("endLine 不能小于 offset"));
            }
        }
        let limit = match args.get("limit") {
            None | Some(Value::Null) => {
                if let Some(end_line) = end_line_opt {
                    (end_line - offset + 1).min(READ_LINE_LIMIT)
                } else {
                    DEFAULT_READ_LINE_LIMIT
                }
            }
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=READ_LINE_LIMIT as u64).contains(n))
                .ok_or_else(|| CommandError::validation("limit 必须在 1 到 2000 之间"))?
                as usize,
        };
        let max_chars = match args.get("maxChars") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .filter(|n| (MIN_READ_MAX_CHARS as u64..=MAX_READ_MAX_CHARS as u64).contains(n))
                    .ok_or_else(|| {
                        CommandError::validation(format!(
                            "maxChars 必须在 {MIN_READ_MAX_CHARS} 到 {MAX_READ_MAX_CHARS} 之间"
                        ))
                    })? as usize,
            ),
        };
        let format = match args.get("format") {
            None | Some(Value::Null) => "compact",
            Some(value) => value
                .as_str()
                .filter(|mode| matches!(*mode, "compact" | "lines"))
                .ok_or_else(|| CommandError::validation("format 必须是 compact 或 lines"))?,
        };

        let note = ctx.host.read_note_full(path)?;
        let normalized_path = note["path"].as_str().unwrap_or(path);
        let text = note["content"].as_str().unwrap_or("");
        let lines: Vec<&str> = text
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let total = lines.len();
        if total > 0 && offset > total {
            return Err(CommandError::validation(format!(
                "offset ({offset}) 超出文档总行数 ({total})"
            )));
        }
        let start = offset.saturating_sub(1).min(total);
        let mut end = (start + limit).min(total);
        if let Some(end_line) = end_line_opt {
            end = end.min(end_line.min(total));
        }

        // 若设置了字符预算，至少保留首行以防单行超长导致分页死循环。
        if let Some(budget) = max_chars {
            let mut chars = 0usize;
            let mut capped = start;
            for (idx, line) in lines[start..end].iter().enumerate() {
                let cost = line.chars().count() + 1;
                if idx > 0 && chars + cost > budget {
                    break;
                }
                chars += cost;
                capped = start + idx + 1;
            }
            end = capped;
        }

        let has_more = end < total;
        let next_offset = has_more.then_some(end + 1);
        let actual_end_line = if end > start { end } else { start };
        let kind = tools_vault::doc_kind_label(normalized_path);

        let value = if format == "lines" {
            let window: Vec<Value> = lines[start..end]
                .iter()
                .enumerate()
                .map(|(index, line)| json!({"number": start + index + 1, "text": line}))
                .collect();
            json!({
                "path": normalized_path,
                "kind": kind,
                "hash": note["hash"],
                "offset": start + 1,
                "endLine": actual_end_line,
                "totalLines": total,
                "hasMore": has_more,
                "nextOffset": next_offset,
                "lines": window,
            })
        } else {
            let compact = lines[start..end]
                .iter()
                .enumerate()
                .map(|(index, line)| format!("{}|{}", start + index + 1, line))
                .collect::<Vec<_>>()
                .join("\n");
            json!({
                "path": normalized_path,
                "kind": kind,
                "hash": note["hash"],
                "offset": start + 1,
                "endLine": actual_end_line,
                "totalLines": total,
                "hasMore": has_more,
                "nextOffset": next_offset,
                "content": compact,
            })
        };
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 创建新 Markdown 笔记（拒绝结构化文档扩展名）。
fn handle_create_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let content = require_str(args, "content")?;
        reject_structured_path(path)?;
        let op = uuid::Uuid::now_v7().to_string();
        let change = ctx.host.apply_note_change(&op, path, content, None).await?;
        Ok(McpToolOutput {
            value: json!({
                "changeId": change.id,
                "path": change.path,
                "state": change.state,
                "afterHash": change.after_hash,
            }),
            images: Vec::new(),
        })
    })
}

/// 凭 expectedHash 乐观锁修改 Markdown 笔记。
fn handle_edit_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let content = require_str(args, "content")?;
        let expected = require_str(args, "expectedHash")?;
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        reject_structured_path(path)?;
        let op = uuid::Uuid::now_v7().to_string();
        let change = ctx
            .host
            .apply_note_change(&op, path, content, Some(expected))
            .await?;
        Ok(McpToolOutput {
            value: json!({
                "changeId": change.id,
                "path": change.path,
                "state": change.state,
                "afterHash": change.after_hash,
            }),
            images: Vec::new(),
        })
    })
}

/// 创建单词组（.qword）。
fn handle_create_word_group<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        ensure_kind(
            path,
            DocumentKind::WordGroup,
            "WORD_GROUP_PATH_INVALID",
            "单词组路径必须以 .qword 结尾",
        )?;
        let entries = parse_word_group_entries(args)?;
        if ctx.host.load_structured_doc(path).await?.is_some() {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "同名单词组已存在，请改用 update_word_group",
            ));
        }
        write_word_group(ctx, path, None, &entries, None).await
    })
}

/// 整体更新单词组（.qword），沿用同词旧页 id 保住复习历史。
fn handle_update_word_group<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        ensure_kind(
            path,
            DocumentKind::WordGroup,
            "WORD_GROUP_PATH_INVALID",
            "单词组路径必须以 .qword 结尾",
        )?;
        let expected = require_str(args, "expectedHash")?;
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        let entries = parse_word_group_entries(args)?;
        let existing = match ctx.host.load_structured_doc(path).await? {
            Some(content) => Some(word_group::parse(&content)?),
            None => {
                return Err(CommandError::new(
                    "WORD_GROUP_NOT_FOUND",
                    "单词组不存在，请先用 create_word_group 创建",
                ))
            }
        };
        write_word_group(ctx, path, existing.as_ref(), &entries, Some(expected)).await
    })
}

/// 创建独立卡组（.qdeck）。
fn handle_create_card_deck<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        ensure_kind(
            path,
            DocumentKind::CardDeck,
            "CARD_DECK_PATH_INVALID",
            "独立卡组路径必须以 .qdeck 结尾",
        )?;
        let entries = parse_card_deck_entries(args)?;
        if ctx.host.load_structured_doc(path).await?.is_some() {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "同名卡组已存在，请改用 update_card_deck",
            ));
        }
        write_card_deck(ctx, path, None, &entries, None).await
    })
}

/// 整体更新独立卡组（.qdeck），沿用同题型与题干旧页 id 保住复习历史。
fn handle_update_card_deck<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        ensure_kind(
            path,
            DocumentKind::CardDeck,
            "CARD_DECK_PATH_INVALID",
            "独立卡组路径必须以 .qdeck 结尾",
        )?;
        let expected = require_str(args, "expectedHash")?;
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        let entries = parse_card_deck_entries(args)?;
        let existing = match ctx.host.load_structured_doc(path).await? {
            Some(content) => Some(card_deck::parse(&content)?),
            None => {
                return Err(CommandError::new(
                    "CARD_DECK_NOT_FOUND",
                    "独立卡组不存在，请先用 create_card_deck 创建",
                ))
            }
        };
        write_card_deck(ctx, path, existing.as_ref(), &entries, Some(expected)).await
    })
}

/// 拒绝用普通笔记工具手写 `.qword` 或 `.qdeck`。
pub(crate) fn reject_structured_path(path: &str) -> Result<(), CommandError> {
    match DocumentKind::of_path(path) {
        Some(DocumentKind::WordGroup) => Err(CommandError::new(
            "WORD_GROUP_TOOL_REQUIRED",
            "单词组请用 create_word_group / update_word_group 写入",
        )),
        Some(DocumentKind::CardDeck) => Err(CommandError::new(
            "CARD_DECK_TOOL_REQUIRED",
            "独立卡组请用 create_card_deck / update_card_deck 写入",
        )),
        _ => Ok(()),
    }
}

/// 校验路径扩展名匹配预期的结构化文档类型。
pub(super) fn ensure_kind(
    path: &str,
    expected: DocumentKind,
    code: &'static str,
    message: &'static str,
) -> Result<(), CommandError> {
    if DocumentKind::of_path(path) != Some(expected) {
        return Err(CommandError::new(code, message));
    }
    Ok(())
}

/// 解析并严格校验单词组词条数组。
pub(super) fn parse_word_group_entries(
    args: &Value,
) -> Result<Vec<word_group::WordGroupEntry>, CommandError> {
    let items = args["words"]
        .as_array()
        .ok_or_else(|| CommandError::new("WORD_GROUP_INVALID", "words 必须是数组"))?;
    if items.is_empty() {
        return Err(CommandError::new(
            "WORD_GROUP_INVALID",
            "单词组至少需要一页",
        ));
    }
    if items.len() > STRUCTURED_PAGE_LIMIT {
        return Err(CommandError::new(
            "WORD_GROUP_INVALID",
            format!("单次最多提交 {STRUCTURED_PAGE_LIMIT} 页，请分批写入"),
        ));
    }
    let mut entries = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let object = item.as_object().ok_or_else(|| {
            CommandError::new(
                "WORD_GROUP_INVALID",
                format!("单词组第 {} 页不是对象", index + 1),
            )
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !WORD_GROUP_FIELDS.contains(&key.as_str()))
        {
            return Err(CommandError::new(
                "WORD_GROUP_INVALID",
                format!("单词组第 {} 页包含未知字段 {key}", index + 1),
            ));
        }
        entries.push(word_group::WordGroupEntry {
            word: optional_string(object, "word", "WORD_GROUP_INVALID", index)?,
            phonetic: optional_string(object, "phonetic", "WORD_GROUP_INVALID", index)?,
            meaning: optional_string(object, "meaning", "WORD_GROUP_INVALID", index)?,
            example: optional_string(object, "example", "WORD_GROUP_INVALID", index)?,
        });
    }
    Ok(entries)
}

/// 解析并严格校验独立卡组卡片数组。
pub(super) fn parse_card_deck_entries(
    args: &Value,
) -> Result<Vec<card_deck::CardDeckEntry>, CommandError> {
    let items = args["cards"]
        .as_array()
        .ok_or_else(|| CommandError::new("CARD_DECK_INVALID", "cards 必须是数组"))?;
    if items.is_empty() {
        return Err(CommandError::new(
            "CARD_DECK_INVALID",
            "卡组至少需要一张卡片",
        ));
    }
    if items.len() > STRUCTURED_PAGE_LIMIT {
        return Err(CommandError::new(
            "CARD_DECK_INVALID",
            format!("单次最多提交 {STRUCTURED_PAGE_LIMIT} 张卡片，请分批写入"),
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
            .find(|key| !CARD_DECK_FIELDS.contains(&key.as_str()))
        {
            return Err(CommandError::new(
                "CARD_DECK_INVALID",
                format!("卡组第 {} 张包含未知字段 {key}", index + 1),
            ));
        }
        let rubric = match object.get("rubric") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) => list
                .iter()
                .map(|value| {
                    value.as_str().map(str::to_string).ok_or_else(|| {
                        CommandError::new(
                            "CARD_DECK_INVALID",
                            format!("卡组第 {} 张的 rubric 元素必须是字符串", index + 1),
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => {
                return Err(CommandError::new(
                    "CARD_DECK_INVALID",
                    format!("卡组第 {} 张的 rubric 必须是字符串数组", index + 1),
                ))
            }
        };
        entries.push(card_deck::CardDeckEntry {
            kind: optional_string(object, "kind", "CARD_DECK_INVALID", index)?,
            front: optional_string(object, "front", "CARD_DECK_INVALID", index)?,
            back: optional_string(object, "back", "CARD_DECK_INVALID", index)?,
            detail: optional_string(object, "detail", "CARD_DECK_INVALID", index)?,
            rubric,
        });
    }
    Ok(entries)
}

/// 读取结构化条目中的可选字符串字段。
fn optional_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
    code: &'static str,
    index: usize,
) -> Result<String, CommandError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(CommandError::new(
            code,
            format!("第 {} 项的 {key} 必须是字符串", index + 1),
        )),
    }
}

/// 领域构造、写盘并同步单词组卡片。
pub(super) async fn write_word_group(
    ctx: &McpToolContext<'_>,
    path: &str,
    existing: Option<&word_group::WordGroupDocument>,
    entries: &[word_group::WordGroupEntry],
    expected: Option<&str>,
) -> Result<McpToolOutput, CommandError> {
    let document = word_group::build_document(existing, entries)?;
    let content = word_group::serialize(&document)?;
    let op = uuid::Uuid::now_v7().to_string();
    let change = ctx
        .host
        .apply_note_change(&op, path, &content, expected)
        .await?;
    Ok(McpToolOutput {
        value: json!({
            "changeId": change.id,
            "path": change.path,
            "state": change.state,
            "afterHash": change.after_hash,
            "pages": document.words.len(),
            "cards": document
                .words
                .iter()
                .filter(|page| word_group::card_fields(page).is_some())
                .count(),
        }),
        images: Vec::new(),
    })
}

/// 领域构造、写盘并同步独立卡组卡片。
pub(super) async fn write_card_deck(
    ctx: &McpToolContext<'_>,
    path: &str,
    existing: Option<&card_deck::CardDeckDocument>,
    entries: &[card_deck::CardDeckEntry],
    expected: Option<&str>,
) -> Result<McpToolOutput, CommandError> {
    let document = card_deck::build_document(existing, entries)?;
    let content = card_deck::serialize(&document)?;
    let op = uuid::Uuid::now_v7().to_string();
    let change = ctx
        .host
        .apply_note_change(&op, path, &content, expected)
        .await?;
    Ok(McpToolOutput {
        value: json!({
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
        }),
        images: Vec::new(),
    })
}
