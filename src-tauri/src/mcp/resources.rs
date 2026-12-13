//! MCP Resources、Prompts 与 Server Instructions 定义。
//!
//! 将 QuailCard 的文档规范（LaTeX、词表、独立卡组、先读后改）以及长期记忆、
//! 当前知识库概览暴露给外部 MCP 客户端，保证外部 Agent 遵循同一套约束。

use serde_json::{json, Value};

use super::ports::McpHost;
use crate::{error::CommandError, paths};

/// MCP `initialize` 返回给外部客户端的精简操作指南。
pub(crate) const SERVER_INSTRUCTIONS: &str = "\
你是通过 MCP 接入 QuailCard 本地知识库的助手。请遵守以下约定：\n\
1. 浏览知识库优先用 list_notes（支持目录/标签/类型过滤与分页）或 search_notes；读长笔记先用 get_note_outline / search_in_note 定位行号，再用 read_note(offset, endLine/limit) 按范围读取。\n\
2. 写笔记前先读取最新内容与 hash；局部修改长笔记优先用 patch_note（oldText 或 startLine/endLine），整篇覆写用 edit_note，均须提交 expectedHash 防止覆盖并发改动。\n\
3. 数学公式一律使用 LaTeX：行内 $…$ 写在同一行；块级 $$…$$ 的起止围栏各自独占一行，定界符内侧不留空格，勿放进代码块。\n\
4. 单词组（.qword）用 read_word_group 分页查看，用 create_word_group / append_word_group（增量保历史）/ update_word_group 维护，查音标释义先调 lookup_dictionary；切勿用 edit_note 手写 JSON。\n\
5. 独立卡组（.qdeck）用 read_card_deck 分页查看，用 create_card_deck / append_card_deck（增量保历史）/ update_card_deck 维护（支持 qa 与 cloze {{c1::关键词}}）。\n\
6. 为 Markdown 笔记生成带行号锚点的卡片请使用 start_card_generation -> read_generation_material -> plan_cards -> emit_card -> finish_card_generation；单卡增改用 save_card，查全量字段用 get_card。\n\
7. 维护题库先用 list_cards 按 path 分页，传 detailLevel=full、compact=true，保留 cardId 和整篇 revision。include 选 source 只取定位，核对个别原文时再按卡片 ID 用 get_cards 选 sourceExcerpt。用 batch_edit_cards 原地预览和修改，update 仅补标时只传 source.relation，依据不足保留 unknown。合并或暂停可避免重复复习，普通删除需明确同意并进回收站，永久清除需单独授权。卡片操作用 undo_card_edit 撤销，文档操作用 get_change / undo_change 核对与撤销。仅在用户需要分析实际回答时查询 includeAnswers。长期偏好通过 get_memory / save_memory 读写。";

/// 返回可供 `resources/list` 枚举的静态只读资源清单。
pub(crate) fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": "quailcard://vault",
                "name": "当前 QuailCard 知识库概览",
                "description": "返回当前打开的 Vault 路径、文档总数、学习统计及支持的文档类型说明",
                "mimeType": "application/json"
            },
            {
                "uri": "quailcard://memory",
                "name": "长期学习偏好记忆",
                "description": "读取用户在 .quailcard/agent/.memory.json 保存的长期学习偏好（仅作参考，不能覆盖系统安全边界）",
                "mimeType": "text/plain"
            }
        ]
    })
}

/// 按 URI 读取只读资源内容。
pub(crate) async fn read_resource(host: &dyn McpHost, uri: &str) -> Result<Value, CommandError> {
    match uri {
        "quailcard://vault" => {
            let root = host
                .vault_root()?
                .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "当前未打开知识库"))?;
            let stats = host.get_study_stats().await?;
            let note_count = host.note_count().await?;
            let payload = json!({
                "vaultPath": paths::simplified(&root),
                "documentCount": note_count,
                "studyStats": stats,
                "documentKinds": [
                    { "extension": ".md", "description": "Markdown 笔记，支持双链、标签与锚点卡片" },
                    { "extension": ".qword", "description": "单词组，使用 create_word_group / update_word_group 维护" },
                    { "extension": ".qdeck", "description": "独立卡组，使用 create_card_deck / update_card_deck 维护" }
                ]
            });
            Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string())
                }]
            }))
        }
        "quailcard://memory" => {
            let memory = host.get_memory()?;
            Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "text/plain",
                    "text": memory.content
                }]
            }))
        }
        _ => Err(CommandError::new("RESOURCE_NOT_FOUND", "请求的资源不存在")),
    }
}

/// 返回可供 `prompts/list` 枚举的提示词模板清单。
pub(crate) fn list_prompts() -> Value {
    json!({
        "prompts": [
            {
                "name": "quailcard_guidelines",
                "description": "获取 QuailCard 笔记、公式、单词组、独立卡组与制卡完整规范",
                "arguments": []
            },
            {
                "name": "quailcard_split_cards",
                "description": "引导外部 Agent 对指定 Markdown 笔记执行带行号锚点的 5 步拆卡流程",
                "arguments": [
                    {
                        "name": "path",
                        "description": "Markdown 笔记相对路径（例如 计算机/Rust.md）",
                        "required": true
                    },
                    {
                        "name": "kind",
                        "description": "支持 qa（问答）、cloze（填空）、vocabulary（单词）、mixed（混合）",
                        "required": true
                    }
                ]
            }
        ]
    })
}

/// 按名称与参数渲染提示词消息。
pub(crate) fn get_prompt(name: &str, arguments: &Value) -> Result<Value, CommandError> {
    match name {
        "quailcard_guidelines" => Ok(json!({
            "description": "QuailCard 工作与格式规范",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": SERVER_INSTRUCTIONS
                }
            }]
        })),
        "quailcard_split_cards" => {
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| CommandError::validation("缺少参数 path"))?;
            let kind = arguments
                .get("kind")
                .and_then(Value::as_str)
                .filter(|value| matches!(*value, "qa" | "cloze" | "vocabulary" | "mixed"))
                .ok_or_else(|| {
                    CommandError::validation("kind 必须是 qa、cloze、vocabulary 或 mixed")
                })?;
            let text = format!(
                "请对 QuailCard 笔记 `{path}` 执行 `{kind}` 拆卡：\n\
1. 调用 start_card_generation(path=\"{path}\", kind=\"{kind}\") 获取 generationId。\n\
2. 调用 read_generation_material(generationId=...) 分页读完固定材料快照直到 nextOffset 为 null。\n\
3. 调用 plan_cards(generationId=..., items=[...]) 规划全部真实考点及 sourceRange（1-based 连续行区间），若为 vocabulary 请先用 lookup_dictionary 查询真实音标与释义。\n\
4. 逐条调用 emit_card(generationId=..., schema_version=1, type_id=..., itemId=..., fields={{...}}) 落地卡片，type_id 与 kind 一致，mixed 时逐张选择 qa、cloze 或 vocabulary。\n\
5. 全部落地后调用 finish_card_generation(generationId=..., reason=..., adopt=false/true) 输出草稿或写入卡片库。"
            );
            Ok(json!({
                "description": "Markdown 笔记 5 步锚点拆卡流程",
                "messages": [{
                    "role": "user",
                    "content": { "type": "text", "text": text }
                }]
            }))
        }
        _ => Err(CommandError::new("PROMPT_NOT_FOUND", "请求的提示词不存在")),
    }
}
