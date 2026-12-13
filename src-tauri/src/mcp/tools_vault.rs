//! MCP 知识库导航、局部编辑、结构化分页读写与图谱工具处理器。
//!
//! 补足长笔记范围定位（大纲 / 篇内检索 / 局部补丁）、大知识库分页浏览、
//! 反链图谱、结构化词组/卡组增量写入以及单卡/长期记忆只读查询。

use serde_json::{json, Value};

use super::{
    ports::McpFuture,
    tools::{
        card_deck_entries_schema, ensure_kind, entry, parse_card_deck_entries,
        parse_word_group_entries, reject_structured_path, require_str, word_group_entries_schema,
        write_card_deck, write_word_group, McpToolContext, McpToolEntry, McpToolOutput,
        ToolAnnotations,
    },
};
use crate::{
    ai::tools::spec::ToolEffect, card_deck, error::CommandError, storage::frontmatter,
    vaultfs::documents::DocumentKind, word_group,
};

/// 列表与结构化分页默认页大小。
const DEFAULT_PAGE_LIMIT: usize = 50;
/// 列表与结构化分页单次最大页大小。
const MAX_PAGE_LIMIT: usize = 200;
/// 篇内检索默认最大命中数。
const DEFAULT_SEARCH_MATCHES: usize = 30;
/// 篇内检索最大命中数上限。
const MAX_SEARCH_MATCHES: usize = 200;

/// 注册知识库浏览、范围导航、局部编辑与结构化增量工具（共 11 个）。
pub(super) fn registry() -> Vec<McpToolEntry> {
    vec![
        entry(
            "list_notes",
            "基于内存索引分页列出知识库文档（.md / .qword / .qdeck），支持按目录、标签与文档类型过滤，适合大于 30 篇的知识库",
            json!({
                "folder": {"type": "string", "description": "可选，仅列出该目录前缀下的文档（例如 计算机）"},
                "tag": {"type": "string", "description": "可选，按标签过滤（不含 # 号）"},
                "kind": {"type": "string", "enum": ["markdown", "wordGroup", "cardDeck"], "description": "可选，按文档类型过滤"},
                "offset": {"type": "integer", "minimum": 0, "description": "可选，0-based 偏移量，默认 0"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "可选，每页条数，默认 50，最大 200"}
            }),
            &[],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_list_notes,
        ),
        entry(
            "get_note_outline",
            "读取 Markdown 笔记的标题大纲（含 1-based 起止行号 startLine/endLine）、frontmatter 标签/别名、总行数与 hash；读长笔记前先调用它定位行范围",
            json!({
                "path": {"type": "string", "description": "Markdown 笔记相对路径"}
            }),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_note_outline,
        ),
        entry(
            "search_in_note",
            "在单篇笔记内按关键词检索匹配行，返回 1-based 行号及可选上下文行，便于快速定位后配合 read_note 或 patch_note 操作",
            json!({
                "path": {"type": "string", "description": "文档相对路径"},
                "query": {"type": "string", "minLength": 1, "description": "搜索关键词（非空）"},
                "caseSensitive": {"type": "boolean", "description": "可选，是否区分大小写，默认 false"},
                "contextLines": {"type": "integer", "minimum": 0, "maximum": 5, "description": "可选，命中行前后附带的上下文行数，默认 1"},
                "maxMatches": {"type": "integer", "minimum": 1, "maximum": 200, "description": "可选，最多返回命中数，默认 30"}
            }),
            &["path", "query"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_search_in_note,
        ),
        entry(
            "patch_note",
            "局部修改 Markdown 笔记（.md）而无需重写全文：支持 oldText/newText 精确替换或 startLine/endLine（1-based 闭区间）按行替换，必须提供 expectedHash，返回可撤销 changeId 与新 afterHash",
            json!({
                "path": {"type": "string", "description": "Markdown 笔记相对路径"},
                "expectedHash": {"type": "string", "description": "刚读取到的整篇笔记 SHA-256 哈希"},
                "oldText": {"type": "string", "description": "文本替换模式：待替换的精确原文片段（与 startLine/endLine 二选一）"},
                "newText": {"type": "string", "description": "替换后的新文本（可为空字符串表示删除）"},
                "replaceAll": {"type": "boolean", "description": "文本替换模式下是否替换全部命中；默认 false 要求唯一命中"},
                "startLine": {"type": "integer", "minimum": 1, "description": "行范围替换模式：1-based 起始行号（包含）"},
                "endLine": {"type": "integer", "minimum": 1, "description": "行范围替换模式：1-based 结束行号（包含）"}
            }),
            &["path", "expectedHash", "newText"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_patch_note,
        ),
        entry(
            "get_backlinks",
            "查询知识库中所有通过 [[双链]] 引用指定 Markdown 笔记的反向链接（含来源路径、标题、1-based 行号与片段）",
            json!({
                "path": {"type": "string", "description": "目标 Markdown 笔记相对路径"}
            }),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_backlinks,
        ),
        entry(
            "read_word_group",
            "分页结构化读取单词组（.qword），返回词条列表与整份文件 hash，包含可供更新的 cardId 和归档、回收站标记",
            json!({
                "path": {"type": "string", "description": "单词组相对路径（.qword）"},
                "offset": {"type": "integer", "minimum": 1, "description": "可选，1-based 起始页序号，默认 1"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "可选，单页词条数，默认 50"}
            }),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_read_word_group,
        ),
        entry(
            "append_word_group",
            "增量向已有单词组（.qword）追加或按单词更新词条：保留所有未提及的旧词及其复习历史，必须提供 expectedHash，适合维护超过 50 词的大词表",
            json!({
                "path": {"type": "string", "description": "单词组相对路径（.qword）"},
                "words": word_group_entries_schema(),
                "expectedHash": {"type": "string", "description": "刚读取到的文件 SHA-256 哈希"}
            }),
            &["path", "words", "expectedHash"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_append_word_group,
        ),
        entry(
            "read_card_deck",
            "分页结构化读取独立卡组（.qdeck），返回问答/填空卡片列表与整份文件 hash，包含可供更新的 cardId 和归档、回收站标记",
            json!({
                "path": {"type": "string", "description": "独立卡组相对路径（.qdeck）"},
                "offset": {"type": "integer", "minimum": 1, "description": "可选，1-based 起始卡序号，默认 1"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "可选，单页卡片数，默认 50"}
            }),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_read_card_deck,
        ),
        entry(
            "append_card_deck",
            "增量向已有独立卡组（.qdeck）追加或按题型与题干更新卡片：保留所有未提及的旧卡及其复习历史，必须提供 expectedHash，适合维护超过 50 张的大卡组",
            json!({
                "path": {"type": "string", "description": "独立卡组相对路径（.qdeck）"},
                "cards": card_deck_entries_schema(),
                "expectedHash": {"type": "string", "description": "刚读取到的文件 SHA-256 哈希"}
            }),
            &["path", "cards", "expectedHash"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_append_card_deck,
        ),
        entry(
            "get_card",
            "按文档路径与 cardId 读取单张卡片的完整字段（包含未截断的正反面、detail、example、aliases、rubricPoints、来源锚点与复习排期）",
            json!({
                "path": {"type": "string", "description": "所属文档相对路径"},
                "cardId": {"type": "string", "description": "卡片 id（可从 list_cards 获取）"}
            }),
            &["path", "cardId"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_card,
        ),
        entry(
            "get_memory",
            "读取用户在 .quailcard/agent/.memory.json 保存的长期学习偏好（与 save_memory 成对）",
            json!({}),
            &[],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_memory,
        ),
    ]
}

/// 分页过滤列出知识库文档。
fn handle_list_notes<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let folder = optional_str(args, "folder")?
            .map(|s| s.trim().trim_matches('/').replace('\\', "/"))
            .filter(|s| !s.is_empty());
        let tag = optional_str(args, "tag")?
            .map(|s| s.trim().trim_start_matches('#').to_lowercase())
            .filter(|s| !s.is_empty());
        let kind = optional_str(args, "kind")?;
        if let Some(ref value) = kind {
            if !matches!(value.as_str(), "markdown" | "wordGroup" | "cardDeck") {
                return Err(CommandError::validation(
                    "kind 必须是 markdown、wordGroup 或 cardDeck",
                ));
            }
        }
        let offset = parse_usize_opt(args, "offset", 0, 0, usize::MAX)?;
        let limit = parse_usize_opt(args, "limit", DEFAULT_PAGE_LIMIT, 1, MAX_PAGE_LIMIT)?;

        let all = ctx.host.list_notes().await?;
        let filtered: Vec<Value> = all
            .into_iter()
            .filter(|note| {
                if let Some(ref prefix) = folder {
                    let matched =
                        note.path == *prefix || note.path.starts_with(&format!("{prefix}/"));
                    if !matched {
                        return false;
                    }
                }
                if let Some(ref expected_kind) = kind {
                    if doc_kind_label(&note.path) != expected_kind.as_str() {
                        return false;
                    }
                }
                if let Some(ref expected_tag) = tag {
                    let tags: Vec<String> =
                        serde_json::from_str(&note.tags_json).unwrap_or_default();
                    if !tags
                        .iter()
                        .any(|item| item.trim_start_matches('#').to_lowercase() == *expected_tag)
                    {
                        return false;
                    }
                }
                true
            })
            .map(|note| {
                let tags: Vec<String> = serde_json::from_str(&note.tags_json).unwrap_or_default();
                json!({
                    "path": note.path,
                    "title": note.title,
                    "kind": doc_kind_label(&note.path),
                    "tags": tags,
                    "aliases": note.aliases,
                    "cardCount": note.card_count,
                    "dueCount": note.due_count,
                })
            })
            .collect();

        let total = filtered.len();
        let start = offset.min(total);
        let end = (start + limit).min(total);
        let items = filtered[start..end].to_vec();
        Ok(McpToolOutput {
            value: json!({
                "total": total,
                "offset": start,
                "limit": limit,
                "hasMore": end < total,
                "nextOffset": (end < total).then_some(end),
                "items": items,
            }),
            images: Vec::new(),
        })
    })
}

/// 提取 Markdown 笔记的标题大纲（含每节起止行号）与 frontmatter 元数据。
fn handle_get_note_outline<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        reject_structured_path(path)?;
        let note = ctx.host.read_note_full(path)?;
        let normalized_path = note["path"].as_str().unwrap_or(path);
        let content = note["content"].as_str().unwrap_or("");
        let lines: Vec<&str> = content
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let total_lines = lines.len();
        let (meta, _) = frontmatter::parse_content(content);
        let headings = extract_markdown_headings(&lines);
        Ok(McpToolOutput {
            value: json!({
                "path": normalized_path,
                "hash": note["hash"],
                "totalLines": total_lines,
                "tags": meta.tags,
                "aliases": meta.aliases,
                "headings": headings,
            }),
            images: Vec::new(),
        })
    })
}

/// 在单篇文档中检索关键词，返回命中行号与前后上下文。
fn handle_search_in_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let query = require_str(args, "query")?;
        if query.is_empty() {
            return Err(CommandError::validation("query 不能为空"));
        }
        let case_sensitive = match args.get("caseSensitive") {
            None | Some(Value::Null) => false,
            Some(value) => value
                .as_bool()
                .ok_or_else(|| CommandError::validation("caseSensitive 必须是布尔值"))?,
        };
        let context_lines = parse_usize_opt(args, "contextLines", 1, 0, 5)?;
        let max_matches = parse_usize_opt(
            args,
            "maxMatches",
            DEFAULT_SEARCH_MATCHES,
            1,
            MAX_SEARCH_MATCHES,
        )?;

        let note = ctx.host.read_note_full(path)?;
        let normalized_path = note["path"].as_str().unwrap_or(path);
        let content = note["content"].as_str().unwrap_or("");
        let lines: Vec<&str> = content
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let needle = if case_sensitive {
            query.to_string()
        } else {
            query.to_lowercase()
        };

        let mut matches = Vec::new();
        let mut total_matches = 0usize;
        for (index, line) in lines.iter().enumerate() {
            let hit = if case_sensitive {
                line.contains(&needle)
            } else {
                line.to_lowercase().contains(&needle)
            };
            if !hit {
                continue;
            }
            total_matches += 1;
            if matches.len() >= max_matches {
                continue;
            }
            let ctx_start = index.saturating_sub(context_lines);
            let ctx_end = (index + context_lines + 1).min(lines.len());
            let snippet = (ctx_start..ctx_end)
                .map(|i| format!("{}|{}", i + 1, lines[i]))
                .collect::<Vec<_>>()
                .join("\n");
            matches.push(json!({
                "line": index + 1,
                "text": line,
                "context": snippet,
            }));
        }

        Ok(McpToolOutput {
            value: json!({
                "path": normalized_path,
                "hash": note["hash"],
                "totalLines": lines.len(),
                "totalMatches": total_matches,
                "truncated": total_matches > matches.len(),
                "matches": matches,
            }),
            images: Vec::new(),
        })
    })
}

/// 局部修改 Markdown 笔记：支持精确文本替换或 1-based 行范围替换。
fn handle_patch_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let expected = require_str(args, "expectedHash")?;
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        let new_text = require_str(args, "newText")?;
        reject_structured_path(path)?;

        let old_text = optional_str(args, "oldText")?;
        let start_line = optional_u64_pos(args, "startLine")?;
        let end_line = optional_u64_pos(args, "endLine")?;
        let has_text_mode = old_text.is_some();
        let has_line_mode = start_line.is_some() || end_line.is_some();
        if has_text_mode == has_line_mode {
            return Err(CommandError::validation(
                "请在 oldText 文本替换与 startLine/endLine 行范围替换之间二选一",
            ));
        }

        let note = ctx.host.read_note(path)?;
        let current_hash = note["hash"].as_str().unwrap_or("");
        if current_hash != expected {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "笔记已变化，请重新读取最新内容与 hash 后再提交局部修改",
            ));
        }
        let raw_content = note["content"].as_str().unwrap_or("");
        let normalized_content = raw_content.replace("\r\n", "\n");
        let normalized_new = new_text.replace("\r\n", "\n");

        let (updated, replaced_count) = if let Some(target) = old_text {
            let target = target.replace("\r\n", "\n");
            if target.is_empty() {
                return Err(CommandError::validation("oldText 不能为空"));
            }
            let replace_all = match args.get("replaceAll") {
                None | Some(Value::Null) => false,
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| CommandError::validation("replaceAll 必须是布尔值"))?,
            };
            let count = normalized_content.matches(&target).count();
            if count == 0 {
                return Err(CommandError::new(
                    "PATCH_TARGET_NOT_FOUND",
                    "未在笔记中找到匹配的 oldText，请核对原文后重试",
                ));
            }
            if count > 1 && !replace_all {
                return Err(CommandError::new(
                    "PATCH_TARGET_AMBIGUOUS",
                    format!(
                        "oldText 在笔记中命中 {count} 处，请补充更多上下文使其唯一，或传 replaceAll=true"
                    ),
                ));
            }
            if replace_all {
                (normalized_content.replace(&target, &normalized_new), count)
            } else {
                (normalized_content.replacen(&target, &normalized_new, 1), 1)
            }
        } else {
            let start = start_line.ok_or_else(|| {
                CommandError::validation("行范围替换需要同时提供 startLine 与 endLine")
            })?;
            let end = end_line.ok_or_else(|| {
                CommandError::validation("行范围替换需要同时提供 startLine 与 endLine")
            })?;
            if end < start {
                return Err(CommandError::validation("endLine 不能小于 startLine"));
            }
            let mut lines: Vec<String> =
                normalized_content.split('\n').map(str::to_string).collect();
            if start > lines.len() || end > lines.len() {
                return Err(CommandError::validation(format!(
                    "行范围 {start}..={end} 超出文档总行数 {}",
                    lines.len()
                )));
            }
            let replacement: Vec<String> = if normalized_new.is_empty() {
                Vec::new()
            } else {
                normalized_new.split('\n').map(str::to_string).collect()
            };
            lines.splice((start - 1)..end, replacement);
            (lines.join("\n"), end - start + 1)
        };

        let op = uuid::Uuid::now_v7().to_string();
        let change = ctx
            .host
            .apply_note_change(&op, path, &updated, Some(expected))
            .await?;
        Ok(McpToolOutput {
            value: json!({
                "changeId": change.id,
                "path": change.path,
                "state": change.state,
                "afterHash": change.after_hash,
                "replacedCount": replaced_count,
            }),
            images: Vec::new(),
        })
    })
}

/// 查询指向指定 Markdown 笔记的全部反向链接。
fn handle_get_backlinks<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        reject_structured_path(path)?;
        let normalized = ctx.host.document_exists(path)?;
        let backlinks = ctx.host.get_backlinks(&normalized).await?;
        Ok(McpToolOutput {
            value: json!({
                "path": normalized,
                "total": backlinks.len(),
                "backlinks": backlinks,
            }),
            images: Vec::new(),
        })
    })
}

/// 分页结构化读取单词组（.qword）。
fn handle_read_word_group<'a, 'b>(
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
        let offset = parse_usize_opt(args, "offset", 1, 1, usize::MAX)?;
        let limit = parse_usize_opt(args, "limit", DEFAULT_PAGE_LIMIT, 1, MAX_PAGE_LIMIT)?;

        let note = ctx.host.read_note_full(path)?;
        let content = note["content"].as_str().unwrap_or("");
        let doc = word_group::parse(content)?;
        let total = doc.words.len();
        if total > 0 && offset > total {
            return Err(CommandError::validation(format!(
                "offset ({offset}) 超出单词组总页数 ({total})"
            )));
        }
        let start = offset.saturating_sub(1).min(total);
        let end = (start + limit).min(total);
        let items: Vec<Value> = doc.words[start..end]
            .iter()
            .enumerate()
            .map(|(i, page)| {
                json!({
                    "index": start + i + 1,
                    "cardId": page.id,
                    "archived": page.archived,
                    "trashed": page.trashed,
                    "word": page.word,
                    "phonetic": page.phonetic,
                    "meaning": page.meaning,
                    "example": page.example,
                })
            })
            .collect();
        Ok(McpToolOutput {
            value: json!({
                "path": note["path"],
                "hash": note["hash"],
                "total": total,
                "offset": start + 1,
                "hasMore": end < total,
                "nextOffset": (end < total).then_some(end + 1),
                "words": items,
            }),
            images: Vec::new(),
        })
    })
}

/// 增量追加或更新单词组（.qword），保留未提及旧词及复习历史。
fn handle_append_word_group<'a, 'b>(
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
        let incoming = parse_word_group_entries(args)?;
        let existing_raw = ctx.host.load_structured_doc(path).await?.ok_or_else(|| {
            CommandError::new(
                "WORD_GROUP_NOT_FOUND",
                "单词组不存在，请先用 create_word_group 创建",
            )
        })?;
        let existing = word_group::parse(&existing_raw)?;
        let mut merged: Vec<word_group::WordGroupEntry> = existing
            .words
            .iter()
            .map(|page| word_group::WordGroupEntry {
                word: page.word.clone(),
                phonetic: page.phonetic.clone(),
                meaning: page.meaning.clone(),
                example: page.example.clone(),
            })
            .collect();
        for entry_item in incoming {
            let key = entry_item.word.trim().to_lowercase();
            if let Some(slot) = merged
                .iter_mut()
                .find(|item| !key.is_empty() && item.word.trim().to_lowercase() == key)
            {
                *slot = entry_item;
            } else {
                merged.push(entry_item);
            }
        }
        let document = word_group::build_document(Some(&existing), &merged)?;
        write_word_group(ctx, path, &document, Some(expected)).await
    })
}

/// 分页结构化读取独立卡组（.qdeck）。
fn handle_read_card_deck<'a, 'b>(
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
        let offset = parse_usize_opt(args, "offset", 1, 1, usize::MAX)?;
        let limit = parse_usize_opt(args, "limit", DEFAULT_PAGE_LIMIT, 1, MAX_PAGE_LIMIT)?;

        let note = ctx.host.read_note_full(path)?;
        let content = note["content"].as_str().unwrap_or("");
        let doc = card_deck::parse(content)?;
        let total = doc.cards.len();
        if total > 0 && offset > total {
            return Err(CommandError::validation(format!(
                "offset ({offset}) 超出卡组总卡数 ({total})"
            )));
        }
        let start = offset.saturating_sub(1).min(total);
        let end = (start + limit).min(total);
        let items: Vec<Value> = doc.cards[start..end]
            .iter()
            .enumerate()
            .map(|(i, page)| {
                json!({
                    "index": start + i + 1,
                    "cardId": page.id,
                    "archived": page.archived,
                    "trashed": page.trashed,
                    "kind": page.kind,
                    "front": page.front,
                    "back": page.back,
                    "detail": page.detail,
                    "rubric": page.rubric,
                })
            })
            .collect();
        Ok(McpToolOutput {
            value: json!({
                "path": note["path"],
                "hash": note["hash"],
                "total": total,
                "offset": start + 1,
                "hasMore": end < total,
                "nextOffset": (end < total).then_some(end + 1),
                "cards": items,
            }),
            images: Vec::new(),
        })
    })
}

/// 增量追加或更新独立卡组（.qdeck），保留未提及旧卡及复习历史。
fn handle_append_card_deck<'a, 'b>(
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
        let incoming = parse_card_deck_entries(args)?;
        let existing_raw = ctx.host.load_structured_doc(path).await?.ok_or_else(|| {
            CommandError::new(
                "CARD_DECK_NOT_FOUND",
                "独立卡组不存在，请先用 create_card_deck 创建",
            )
        })?;
        let existing = card_deck::parse(&existing_raw)?;
        let mut merged: Vec<card_deck::CardDeckEntry> = existing
            .cards
            .iter()
            .map(|page| card_deck::CardDeckEntry {
                kind: page.kind.clone(),
                front: page.front.clone(),
                back: page.back.clone(),
                detail: page.detail.clone(),
                rubric: page.rubric.clone(),
            })
            .collect();
        for entry_item in incoming {
            let front_key = entry_item.front.trim().to_lowercase();
            let kind_key = entry_item.kind.trim().to_lowercase();
            if let Some(slot) = merged.iter_mut().find(|item| {
                !front_key.is_empty()
                    && item.kind.trim().to_lowercase() == kind_key
                    && item.front.trim().to_lowercase() == front_key
            }) {
                *slot = entry_item;
            } else {
                merged.push(entry_item);
            }
        }
        let document = card_deck::build_document(Some(&existing), &merged)?;
        write_card_deck(ctx, path, &document, Some(expected)).await
    })
}

/// 读取单张卡片的完整字段。
fn handle_get_card<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let card_id = require_str(args, "cardId")?;
        let normalized = ctx.host.document_exists(path)?;
        let card = ctx
            .host
            .get_card(&normalized, card_id)
            .await?
            .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "指定文档下不存在该卡片"))?;
        Ok(McpToolOutput {
            value: json!(card),
            images: Vec::new(),
        })
    })
}

/// 读取用户的长期学习偏好记忆。
fn handle_get_memory<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    _args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let memory = ctx.host.get_memory()?;
        Ok(McpToolOutput {
            value: json!(memory),
            images: Vec::new(),
        })
    })
}

/// 返回路径对应的文档类型字符串标签。
pub(super) fn doc_kind_label(path: &str) -> &'static str {
    match DocumentKind::of_path(path) {
        Some(DocumentKind::WordGroup) => "wordGroup",
        Some(DocumentKind::CardDeck) => "cardDeck",
        _ => "markdown",
    }
}

/// 提取 Markdown 标题大纲（跳过围栏代码块与 YAML frontmatter），计算每个标题节的 1-based 闭区间行号。
fn extract_markdown_headings(lines: &[&str]) -> Vec<Value> {
    let mut raw: Vec<(usize, String, usize)> = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '\0';
    let mut index = 0usize;

    // 跳过位于首行的 YAML frontmatter，防止 `---` 或注释被误判为标题。
    if lines.first().is_some_and(|line| line.trim() == "---") {
        index = 1;
        while index < lines.len() {
            if lines[index].trim() == "---" || lines[index].trim() == "..." {
                index += 1;
                break;
            }
            index += 1;
        }
    }

    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        if !in_fence {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fence = true;
                fence_char = trimmed.chars().next().unwrap_or('`');
                index += 1;
                continue;
            }
            if let Some((level, text)) = parse_atx_heading(trimmed) {
                raw.push((level, text, index + 1));
            }
        } else if trimmed.starts_with(&fence_char.to_string().repeat(3)) {
            in_fence = false;
        }
        index += 1;
    }

    let total_lines = lines.len();
    raw.iter()
        .enumerate()
        .map(|(idx, (level, text, start_line))| {
            let end_line = raw
                .iter()
                .skip(idx + 1)
                .find(|(next_level, _, _)| *next_level <= *level)
                .map(|(_, _, next_start)| next_start.saturating_sub(1))
                .unwrap_or(total_lines)
                .max(*start_line);
            json!({
                "level": level,
                "text": text,
                "startLine": start_line,
                "endLine": end_line,
            })
        })
        .collect()
}

/// 解析单行 ATX 标题（`#` 到 `######` 后跟空白）。
fn parse_atx_heading(trimmed: &str) -> Option<(usize, String)> {
    let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        return None;
    }
    Some((hashes, title.to_string()))
}

/// 解析可选字符串参数。
fn optional_str(args: &Value, key: &str) -> Result<Option<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(CommandError::validation(format!("参数 {key} 必须是字符串"))),
    }
}

/// 解析可选正整数参数。
fn optional_u64_pos(args: &Value, key: &str) -> Result<Option<usize>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|n| *n >= 1)
            .map(|n| Some(n as usize))
            .ok_or_else(|| CommandError::validation(format!("参数 {key} 必须是正整数"))),
    }
}

/// 解析带边界的可选非负整数参数。
fn parse_usize_opt(
    args: &Value,
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (*n >= min) && (*n <= max))
            .ok_or_else(|| {
                CommandError::validation(format!("参数 {key} 必须在 {min} 到 {max} 之间"))
            }),
    }
}
