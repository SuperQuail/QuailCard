//! MCP 学习、词典、卡片/拆卡、视频、只读复习、撤销与记忆工具处理器。

use serde_json::{json, Value};

use super::{
    ports::McpFuture,
    tools::{
        entry, reject_structured_path, require_str, McpToolContext, McpToolEntry, McpToolImage,
        McpToolOutput, ToolAnnotations,
    },
};
use crate::{
    ai::tools::spec::ToolEffect,
    error::CommandError,
    models::{CardInput, CardSource, ReviewQueueFilter},
};

/// 注册词典、卡片、5 步拆卡、视频、只读复习、变更撤销与长期记忆共 18 个工具。
pub(super) fn registry() -> Vec<McpToolEntry> {
    vec![
        entry(
            "lookup_dictionary",
            "批量查询内置 ECDICT 英汉词典的真实音标、释义、词频与词形变化；整理单词组或讲解生词前使用",
            json!({"words": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 50}}),
            &["words"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_lookup_dictionary,
        ),
        entry(
            "list_cards",
            "列出指定笔记、单词组或独立卡组的卡片摘要（id、类型、正反面）；删除前先用它确认 cardId",
            json!({"path": {"type": "string"}}),
            &["path"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_list_cards,
        ),
        entry(
            "delete_card",
            "删除指定文档下的一张卡片，cardId 必须来自 list_cards；删除不可撤销，仅在用户明确要求时调用",
            json!({"path": {"type": "string"}, "cardId": {"type": "string"}}),
            &["path", "cardId"],
            ToolEffect::Mutate,
            ToolAnnotations::destructive(),
            handle_delete_card,
        ),
        entry(
            "save_card",
            "直接为已有 Markdown 笔记新增或更新单张学习卡片（qa / vocabulary / cloze）；带 id 时更新现有卡片并保留复习历史",
            json!({
                "notePath": {"type": "string"},
                "id": {"type": "string", "description": "可选，更新既有卡片时传入"},
                "kind": {"type": "string", "enum": ["qa", "vocabulary", "cloze"]},
                "front": {"type": "string"},
                "back": {"type": "string"},
                "detail": {"type": "string"},
                "example": {"type": "string"},
                "aliases": {"type": "array", "items": {"type": "string"}},
                "rubric": {"type": "array", "items": {"type": "string"}},
                "sourceRef": {"type": "string"},
                "source": {
                    "type": "object",
                    "properties": {
                        "from": {"type": "integer", "minimum": 0},
                        "to": {"type": "integer", "minimum": 0},
                        "excerpt": {"type": "string"},
                        "prefix": {"type": "string"},
                        "suffix": {"type": "string"}
                    },
                    "required": ["from", "to", "excerpt", "prefix", "suffix"],
                    "additionalProperties": false
                }
            }),
            &["notePath", "kind", "front", "back"],
            ToolEffect::Mutate,
            ToolAnnotations::local_write(),
            handle_save_card,
        ),
        entry(
            "start_card_generation",
            "启动 Markdown 笔记 5 步锚点拆卡会话，冻结材料快照并返回 generationId；随后按顺序调用 read_generation_material -> plan_cards -> emit_card -> finish_card_generation",
            json!({
                "path": {"type": "string"},
                "kind": {"type": "string", "enum": ["qa", "vocabulary"]}
            }),
            &["path", "kind"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_start_card_generation,
        ),
        entry(
            "read_generation_material",
            "按 generationId 分页读取拆卡会话的固定材料快照（1-based 行号）；规划 sourceRange 必须使用这里的行号",
            json!({
                "generationId": {"type": "string"},
                "offset": {"type": "integer", "minimum": 1},
                "limit": {"type": "integer", "minimum": 1, "maximum": 2000}
            }),
            &["generationId"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_read_generation_material,
        ),
        entry(
            "plan_cards",
            "按 generationId 与 itemId 增量提交或修正考点计划；保留有效项，sourceRange 为 1-based 闭区间连续行范围",
            json!({
                "generationId": {"type": "string"},
                "removeItemIds": {"type": "array", "items": {"type": "string"}},
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "itemId": {"type": "string", "minLength": 1, "maxLength": 128},
                            "keyword": {"type": "string", "minLength": 1},
                            "sourceRange": {
                                "anyOf": [
                                    {
                                        "type": "object",
                                        "properties": {
                                            "startLine": {"type": "integer", "minimum": 1},
                                            "endLine": {"type": "integer", "minimum": 1}
                                        },
                                        "required": ["startLine", "endLine"],
                                        "additionalProperties": false
                                    },
                                    {"type": "null"}
                                ]
                            },
                            "imageRef": {"type": ["string", "null"]}
                        },
                        "required": ["itemId", "keyword", "sourceRange", "imageRef"],
                        "additionalProperties": false
                    }
                }
            }),
            &["generationId", "items"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_plan_cards,
        ),
        entry(
            "emit_card",
            "按 generationId 与已规划的 itemId 落地单张卡片草稿，后端自动提取精确 UTF-16 来源锚点；qa 必填 fields: front/back/detail/rubric，vocabulary 必填 fields: front/back/detail/example/aliases",
            json!({
                "generationId": {"type": "string"},
                "schema_version": {"type": "integer", "enum": [1]},
                "type_id": {"type": "string", "enum": ["qa", "vocabulary"]},
                "itemId": {"type": "string"},
                "fields": {"type": "object"}
            }),
            &["generationId", "schema_version", "type_id", "itemId", "fields"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_emit_card,
        ),
        entry(
            "finish_card_generation",
            "结束拆卡会话并返回校验后的草稿列表；adopt 默认 false 仅返回草稿，传 true 时复核笔记 hash 后直接写入卡片库",
            json!({
                "generationId": {"type": "string"},
                "reason": {"type": "string"},
                "adopt": {"type": "boolean"}
            }),
            &["generationId", "reason"],
            ToolEffect::Mutate,
            ToolAnnotations::local_write(),
            handle_finish_card_generation,
        ),
        entry(
            "video_transcript",
            "把 B 站视频链接转成带时间轴的转录（优先读平台字幕，无字幕走本地 Whisper 转写，不依赖内置模型供应商）；返回 taskId 与首屏转录",
            video_schema(),
            &["url"],
            ToolEffect::External,
            ToolAnnotations::external_video(false),
            handle_video_transcript,
        ),
        entry(
            "video_transcript_read",
            "按 taskId 与字符偏移分页读取完整视频转录，每页最多 12000 字符",
            json!({
                "taskId": {"type": "string"},
                "offset": {"type": "integer", "minimum": 0},
                "limit": {"type": "integer", "minimum": 1, "maximum": 12000}
            }),
            &["taskId", "offset", "limit"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_video_transcript_read,
        ),
        entry(
            "video_note",
            "把 B 站视频链接整理成结构化 Markdown 笔记并保存到知识库（需先在 QuailCard 中配置活动模型供应商）",
            video_schema(),
            &["url"],
            ToolEffect::External,
            ToolAnnotations::external_video(true),
            handle_video_note,
        ),
        entry(
            "video_shot",
            "抽取视频任务里某一秒的画面保存至附件目录，返回 Markdown 图片路径并附带 JPEG 图像供视觉复核",
            json!({
                "taskId": {"type": "string"},
                "at": {"type": "number", "minimum": 0},
                "reason": {"type": "string"}
            }),
            &["taskId", "at"],
            ToolEffect::External,
            ToolAnnotations::external_video(false),
            handle_video_shot,
        ),
        entry(
            "get_review_queue",
            "只读查询复习队列：支持按目录、标签、笔记、题型及模式（due 今日到期 / wrong 顽固错题 / cram 考前突击）筛选，不改动复习排期",
            json!({
                "mode": {"type": "string", "enum": ["due", "wrong", "cram"]},
                "folder": {"type": "string"},
                "tag": {"type": "string"},
                "notePath": {"type": "string"},
                "kinds": {"type": "array", "items": {"type": "string", "enum": ["qa", "vocabulary", "cloze", "ai"]}},
                "applyDailyLimits": {"type": "boolean"},
                "tzOffsetMinutes": {"type": "integer", "minimum": -720, "maximum": 840},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200}
            }),
            &[],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_review_queue,
        ),
        entry(
            "get_study_dashboard",
            "只读查询学习看板汇总（今日待复习、总卡数、今日已学、连续天数、掌握度分布与近 12 周热力图）",
            json!({
                "tzOffsetMinutes": {"type": "integer", "minimum": -720, "maximum": 840}
            }),
            &[],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_study_dashboard,
        ),
        entry(
            "get_change",
            "按 changeId 查询某次文档改动的详细记录与当前磁盘状态（applied / undone / conflict）",
            json!({"changeId": {"type": "string"}}),
            &["changeId"],
            ToolEffect::Read,
            ToolAnnotations::read_only(),
            handle_get_change,
        ),
        entry(
            "undo_change",
            "按 changeId 撤销一次文档改动并同步刷新索引与卡片；若文档已有后续人工修改或关联卡片会安全拒绝",
            json!({"changeId": {"type": "string"}}),
            &["changeId"],
            ToolEffect::Write,
            ToolAnnotations::local_write(),
            handle_undo_change,
        ),
        entry(
            "save_memory",
            "保存用户的长期学习偏好至 .quailcard/agent/.memory.json（最多 8000 字）；仅在用户明确要求记住时调用",
            json!({"content": {"type": "string"}}),
            &["content"],
            ToolEffect::Mutate,
            ToolAnnotations::local_write(),
            handle_save_memory,
        ),
    ]
}

/// 视频工具共用参数 Schema。
fn video_schema() -> Value {
    json!({
        "url": {"type": "string"},
        "pages": {"type": "array", "items": {"type": "integer", "minimum": 1}, "maxItems": 50},
        "quality": {"type": "integer", "minimum": 1, "maximum": 127},
        "screenshots": {"type": "boolean"},
        "forceTranscribe": {"type": "boolean"}
    })
}

/// 批量查询内置 ECDICT 词典。
fn handle_lookup_dictionary<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let value = ctx.host.lookup_dictionary(args).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 列出指定文档关联的卡片摘要。
fn handle_list_cards<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        ctx.host.read_note(path)?;
        let value = ctx.host.list_cards(path).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 删除指定文档下的一张卡片。
fn handle_delete_card<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let card_id = require_str(args, "cardId")?;
        ctx.host.read_note(path)?;
        let value = ctx.host.delete_card(path, card_id).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 为 Markdown 笔记直接新增或更新单张卡片。
fn handle_save_card<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let note_path = require_str(args, "notePath")?;
        reject_structured_path(note_path)?;
        // 写卡前确认目标笔记真实存在且路径安全。
        ctx.host.read_note(note_path)?;
        let kind = require_str(args, "kind")?;
        if !matches!(kind, "qa" | "vocabulary" | "cloze") {
            return Err(CommandError::validation(
                "kind 必须是 qa、vocabulary 或 cloze",
            ));
        }
        let front = require_str(args, "front")?.to_string();
        let back = require_str(args, "back")?.to_string();
        let id = optional_str_field(args, "id")?;
        let detail = optional_str_field(args, "detail")?;
        let example = optional_str_field(args, "example")?;
        let source_ref = optional_str_field(args, "sourceRef")?;
        let aliases = optional_string_vec(args, "aliases")?;
        let rubric = optional_string_vec(args, "rubric")?;
        let source: Option<CardSource> = match args.get("source") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                serde_json::from_value(value.clone())
                    .map_err(|_| CommandError::validation("source 锚点格式无效"))?,
            ),
        };
        let card = ctx
            .host
            .save_card(CardInput {
                id,
                note_path: note_path.to_string(),
                source_ref,
                source,
                kind: kind.to_string(),
                front,
                back,
                detail,
                example,
                aliases,
                rubric,
            })
            .await?;
        Ok(McpToolOutput {
            value: json!(card),
            images: Vec::new(),
        })
    })
}

/// 启动 5 步锚点拆卡会话。
fn handle_start_card_generation<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let path = require_str(args, "path")?;
        let kind = require_str(args, "kind")?;
        let value = ctx.generation.start(ctx.host, path, kind).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 分页读取拆卡固定材料快照。
fn handle_read_generation_material<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let generation_id = require_str(args, "generationId")?;
        let offset = args
            .get("offset")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let value = ctx
            .generation
            .read_material(generation_id, offset, limit)
            .await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 增量提交或修正拆卡考点清单。
fn handle_plan_cards<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let generation_id = require_str(args, "generationId")?;
        let items = args
            .get("items")
            .cloned()
            .ok_or_else(|| CommandError::validation("缺少 items 参数"))?;
        let remove = args.get("removeItemIds").cloned();
        let value = ctx
            .generation
            .plan_cards(generation_id, items, remove)
            .await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 按 itemId 落地单张锚点草稿卡。
fn handle_emit_card<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let generation_id = require_str(args, "generationId")?;
        let schema_version = args
            .get("schema_version")
            .and_then(Value::as_u64)
            .ok_or_else(|| CommandError::validation("schema_version 必须是整数 1"))?;
        let type_id = require_str(args, "type_id")?;
        let item_id = require_str(args, "itemId")?;
        let fields = args
            .get("fields")
            .cloned()
            .ok_or_else(|| CommandError::validation("缺少 fields 参数"))?;
        let value = ctx
            .generation
            .emit_card(generation_id, schema_version, type_id, item_id, fields)
            .await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 结束拆卡会话，输出草稿或直接采纳写入卡片库。
fn handle_finish_card_generation<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let generation_id = require_str(args, "generationId")?;
        let reason = require_str(args, "reason")?;
        let adopt = match args.get("adopt") {
            None | Some(Value::Null) => false,
            Some(value) => value
                .as_bool()
                .ok_or_else(|| CommandError::validation("adopt 必须是布尔值"))?,
        };
        let value = ctx
            .generation
            .finish(ctx.host, generation_id, reason, adopt)
            .await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 运行 B 站视频字幕转录任务。
fn handle_video_transcript<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        validate_video_args(args)?;
        let url = require_str(args, "url")?;
        let value = ctx.host.video_transcript(url, args).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 分页读取视频转录全文。
fn handle_video_transcript_read<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        validate_video_args(args)?;
        let task_id = require_str(args, "taskId")?;
        let offset = args["offset"].as_u64().unwrap_or(0) as usize;
        let limit = args["limit"].as_u64().unwrap_or(6000) as usize;
        let value = ctx
            .host
            .video_transcript_read(task_id, offset, limit)
            .await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 运行 B 站视频结构化笔记整理任务。
fn handle_video_note<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        validate_video_args(args)?;
        let url = require_str(args, "url")?;
        let value = ctx.host.video_note(url, args).await?;
        Ok(McpToolOutput {
            value,
            images: Vec::new(),
        })
    })
}

/// 抽取指定秒数视频画面并以 MCP 原生图片块返回。
fn handle_video_shot<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        validate_video_args(args)?;
        let task_id = require_str(args, "taskId")?;
        let at = args["at"]
            .as_f64()
            .ok_or_else(|| CommandError::validation("at 必须是有效秒数"))?;
        let mut data = ctx.host.video_shot(task_id, at).await?;
        let images = extract_shot_image(&mut data);
        Ok(McpToolOutput {
            value: data,
            images,
        })
    })
}

/// 只读查询复习队列（替代桌面交互式 start_review）。
fn handle_get_review_queue<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let mode = match args.get("mode") {
            None | Some(Value::Null) => "due".to_string(),
            Some(value) => {
                let text = value
                    .as_str()
                    .filter(|m| matches!(*m, "due" | "wrong" | "cram"))
                    .ok_or_else(|| CommandError::validation("mode 必须是 due、wrong 或 cram"))?;
                text.to_string()
            }
        };
        let limit = match args.get("limit") {
            None | Some(Value::Null) => 50usize,
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=200).contains(n))
                .ok_or_else(|| CommandError::validation("limit 必须在 1 到 200 之间"))?
                as usize,
        };
        let filter = ReviewQueueFilter {
            folder: optional_str_field(args, "folder")?,
            tag: optional_str_field(args, "tag")?,
            note_path: optional_str_field(args, "notePath")?,
            kinds: optional_string_vec(args, "kinds")?,
            mode,
            apply_daily_limits: args
                .get("applyDailyLimits")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tz_offset_minutes: parse_tz_offset(args)?,
        };
        let mut cards = ctx.host.get_review_queue(filter).await?;
        let total = cards.len();
        cards.truncate(limit);
        Ok(McpToolOutput {
            value: json!({
                "total": total,
                "truncated": total > cards.len(),
                "cards": cards,
            }),
            images: Vec::new(),
        })
    })
}

/// 只读查询学习看板统计与热力图。
fn handle_get_study_dashboard<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let tz = parse_tz_offset(args)?;
        let dashboard = ctx.host.get_study_dashboard(tz).await?;
        Ok(McpToolOutput {
            value: json!(dashboard),
            images: Vec::new(),
        })
    })
}

/// 查询某次写入操作的改动详情。
fn handle_get_change<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let change_id = require_str(args, "changeId")?;
        let change = ctx.host.get_change(change_id)?;
        Ok(McpToolOutput {
            value: json!(change),
            images: Vec::new(),
        })
    })
}

/// 撤销指定改动记录并同步刷新索引。
fn handle_undo_change<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let change_id = require_str(args, "changeId")?;
        let change = ctx.host.undo_change(change_id).await?;
        Ok(McpToolOutput {
            value: json!(change),
            images: Vec::new(),
        })
    })
}

/// 保存用户长期学习偏好。
fn handle_save_memory<'a, 'b>(
    ctx: &'a McpToolContext<'b>,
    args: &'a Value,
) -> McpFuture<'a, McpToolOutput> {
    Box::pin(async move {
        let content = require_str(args, "content")?;
        let memory = ctx.host.save_memory(content).await?;
        Ok(McpToolOutput {
            value: json!(memory),
            images: Vec::new(),
        })
    })
}

/// 解析可选字符串字段。
fn optional_str_field(args: &Value, key: &str) -> Result<Option<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(CommandError::validation(format!("参数 {key} 必须是字符串"))),
    }
}

/// 解析可选字符串数组字段。
fn optional_string_vec(args: &Value, key: &str) -> Result<Vec<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| CommandError::validation(format!("参数 {key} 元素必须是字符串")))
            })
            .collect(),
        Some(_) => Err(CommandError::validation(format!(
            "参数 {key} 必须是字符串数组"
        ))),
    }
}

/// 解析并校验时区分钟偏移（-720..=840，默认 0）。
fn parse_tz_offset(args: &Value) -> Result<i32, CommandError> {
    match args.get("tzOffsetMinutes") {
        None | Some(Value::Null) => Ok(0),
        Some(value) => value
            .as_i64()
            .filter(|n| (-720..=840).contains(n))
            .map(|n| n as i32)
            .ok_or_else(|| CommandError::validation("tzOffsetMinutes 必须在 -720 到 840 之间")),
    }
}

/// 严格校验视频工具参数边界，避免异常输入触发无界下载。
fn validate_video_args(args: &Value) -> Result<(), CommandError> {
    for (key, value) in args
        .as_object()
        .ok_or_else(|| CommandError::validation("视频参数必须为对象"))?
    {
        let valid = match key.as_str() {
            "url" | "taskId" => value
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 4096),
            "pages" => value.as_array().is_some_and(|pages| {
                pages.len() <= 50
                    && pages
                        .iter()
                        .all(|p| p.as_u64().is_some_and(|n| n > 0 && n <= u32::MAX as u64))
            }),
            "quality" => value.as_u64().is_some_and(|n| (1..=127).contains(&n)),
            "at" => value
                .as_f64()
                .is_some_and(|n| n.is_finite() && (0.0..=86_400.0).contains(&n)),
            "reason" => value.as_str().is_some_and(|s| s.chars().count() <= 200),
            "screenshots" | "forceTranscribe" => value.is_boolean(),
            "offset" => value.as_u64().is_some_and(|n| n <= usize::MAX as u64),
            "limit" => value.as_u64().is_some_and(|n| (1..=12000).contains(&n)),
            _ => false,
        };
        if !valid {
            return Err(CommandError::validation("视频工具参数类型或范围无效"));
        }
    }
    Ok(())
}

/// 从 `video_shot` 返回体剥离 Base64 图片并封装为 MCP 图像内容块。
fn extract_shot_image(data: &mut Value) -> Vec<McpToolImage> {
    let Some(image) = data.get("image").cloned() else {
        return Vec::new();
    };
    if let Some(object) = data.as_object_mut() {
        object.remove("image");
    }
    let Some(data_base64) = image.get("dataBase64").and_then(Value::as_str) else {
        return Vec::new();
    };
    let mime_type = image
        .get("mimeType")
        .and_then(Value::as_str)
        .unwrap_or("image/jpeg")
        .to_string();
    vec![McpToolImage {
        mime_type,
        data_base64: data_base64.to_string(),
    }]
}
