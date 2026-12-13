//! Agent 工具处理器：笔记、学习、词典与记忆。声明与注册表在 agent_tools。

use super::{block, ToolContext, ToolOutcome};
use crate::error::CommandError;
use crate::services::agent_ports::AgentFuture;
use crate::services::generation_dictionary::resolve_lookup_result;
use crate::vaultfs::documents::DocumentKind;
use crate::word_group;
use serde_json::{json, Value};

/// 单词组单次提交的页数上限：与工具 Schema 的 maxItems 保持一致。
const WORD_GROUP_PAGE_LIMIT: usize = 50;

/// 单词组页允许的字段；id 由后端生成，模型不能指定或猜。
const WORD_GROUP_PAGE_FIELDS: [&str; 4] = ["word", "phonetic", "meaning", "example"];

/// 路径统一正斜线，范围判断不能被大小写或路径别名绕过。
pub(super) fn scoped(scope: &[String], path: &str) -> Result<(), CommandError> {
    if path.contains('\\') || (!scope.is_empty() && !scope.iter().any(|p| p == path)) {
        return Err(CommandError::new(
            "AGENT_SCOPE_DENIED",
            "该笔记不在本轮允许范围内",
        ));
    }
    Ok(())
}

/// 字符串参数已经过 Schema 校验。
pub(super) fn string<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or("")
}

/// 搜索由仓库保证不返回所选范围之外的内容。
pub(super) fn search(context: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    Ok(ToolOutcome {
        value: context
            .repository
            .search(string(args, "query"), context.scope)?,
        ..Default::default()
    })
}

/// 单次读取返回的最大行数；超大笔记必须按 nextOffset 分页，避免一次灌满上下文。
pub(super) const READ_LINE_LIMIT: usize = 2_000;

/// 读取前检查范围，路径安全由仓库再次验证；返回带行号的窗口与继续读的 nextOffset。
pub(super) fn read(context: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    let path = string(args, "path");
    scoped(context.scope, path)?;
    let note = context.repository.read(path)?;
    let text = note["content"].as_str().unwrap_or("");
    let offset = (args["offset"].as_u64().unwrap_or(1).max(1) as usize).saturating_sub(1);
    let limit = args["limit"]
        .as_u64()
        .unwrap_or(READ_LINE_LIMIT as u64)
        .clamp(1, READ_LINE_LIMIT as u64) as usize;
    let lines = text.split('\n').collect::<Vec<_>>();
    let total = lines.len();
    let start = offset.min(total);
    let end = (start + limit).min(total);
    let window = lines[start..end]
        .iter()
        .enumerate()
        .map(|(index, line)| json!({"number": start + index + 1, "text": line}))
        .collect::<Vec<_>>();
    Ok(ToolOutcome {
        value: json!({
            "path": path,
            "hash": note["hash"],
            "offset": start + 1,
            "totalLines": total,
            "lines": window,
            "nextOffset": (end < total).then_some(end + 1),
        }),
        message: Some(block("note", path, json!({"path":path}))),
        pause: false,
        generation: None,
        images: Vec::new(),
    })
}

/// 创建允许新文件，但路径必须是普通 Markdown、落在授权目录前缀内且不存在。
pub(super) fn create(context: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    // 执行期二次校验：definitions 只是声明，写盘前必须按本会话 writeScope 复核。
    context.write_scope.check_create(string(args, "path"))?;
    reject_word_group_path(string(args, "path"))?;
    change(context, args, None)
}

/// 编辑必须持有当前范围内已读取内容的版本，且目标在授权写入范围内。
pub(super) fn edit(context: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    scoped(context.scope, string(args, "path"))?;
    context.write_scope.check_edit(string(args, "path"))?;
    reject_word_group_path(string(args, "path"))?;
    change(context, args, Some(string(args, "expectedHash")))
}

/// 单词组与独立卡组必须走专用工具：手写 JSON 会绕过页 id 与卡片物化规则。
fn reject_word_group_path(path: &str) -> Result<(), CommandError> {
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

/// 单词组路径必须是 .qword：避免把结构化内容写进 Markdown 笔记。
fn ensure_word_group_path(path: &str) -> Result<(), CommandError> {
    if DocumentKind::of_path(path) != Some(DocumentKind::WordGroup) {
        return Err(CommandError::new(
            "WORD_GROUP_PATH_INVALID",
            "单词组路径必须以 .qword 结尾",
        ));
    }
    Ok(())
}

/// 解析 words 数组：逐项校验字段与类型，未知字段直接拒绝。
fn word_group_entries(args: &Value) -> Result<Vec<word_group::WordGroupEntry>, CommandError> {
    let items = args["words"]
        .as_array()
        .ok_or_else(|| CommandError::new("WORD_GROUP_INVALID", "words 必须是数组"))?;
    if items.is_empty() {
        return Err(CommandError::new(
            "WORD_GROUP_INVALID",
            "单词组至少需要一页",
        ));
    }
    if items.len() > WORD_GROUP_PAGE_LIMIT {
        return Err(CommandError::new(
            "WORD_GROUP_INVALID",
            format!("单次最多提交 {WORD_GROUP_PAGE_LIMIT} 页，请分批写入"),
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
            .find(|key| !WORD_GROUP_PAGE_FIELDS.contains(&key.as_str()))
        {
            return Err(CommandError::new(
                "WORD_GROUP_INVALID",
                format!("单词组第 {} 页包含未知字段 {key}", index + 1),
            ));
        }
        let mut fields = Vec::with_capacity(WORD_GROUP_PAGE_FIELDS.len());
        for key in WORD_GROUP_PAGE_FIELDS {
            let text = match object.get(key) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(text)) => text.clone(),
                Some(_) => {
                    return Err(CommandError::new(
                        "WORD_GROUP_INVALID",
                        format!("单词组第 {} 页的 {key} 必须是字符串", index + 1),
                    ));
                }
            };
            fields.push(text);
        }
        entries.push(word_group::WordGroupEntry {
            word: fields[0].clone(),
            phonetic: fields[1].clone(),
            meaning: fields[2].clone(),
            example: fields[3].clone(),
        });
    }
    Ok(entries)
}

/// 返回精简操作凭据，完整差异从独立记录加载。
fn change(
    context: &ToolContext<'_>,
    args: &Value,
    expected: Option<&str>,
) -> Result<ToolOutcome, CommandError> {
    let change = context.repository.change(
        context.operation,
        string(args, "path"),
        string(args, "content"),
        expected,
    )?;
    let data = json!({"changeId":change.id,"path":change.path,"state":change.state,"afterHash":change.after_hash});
    Ok(ToolOutcome {
        value: data.clone(),
        message: Some(block("change", "笔记改动", data)),
        pause: false,
        generation: None,
        images: Vec::new(),
    })
}

/// 正式复习交给用户交互，不向模型暴露写入评分工具。
pub(super) fn review(context: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    let mut filter: crate::models::ReviewQueueFilter = serde_json::from_value(args.clone())
        .map_err(|_| CommandError::validation("复习参数格式错误"))?;
    let practice = args.get("practiceOnly").map_or(Ok(false), |v| {
        v.as_bool()
            .ok_or_else(|| CommandError::validation("practiceOnly 必须是布尔值"))
    })?;
    if !matches!(
        filter.mode.as_str(),
        "today" | "notes" | "cards" | "weak" | "wrong" | "new" | "random"
    ) || filter.limit.is_some_and(|n| !(1..=200).contains(&n))
        || filter.order.as_deref().is_some_and(|o| {
            !matches!(
                o,
                "default" | "difficulty" | "due" | "weak" | "random" | "source" | "input"
            )
        })
        || filter.card_ids.iter().any(|id| id.trim().is_empty())
        || ((filter.mode == "cards" || filter.order.as_deref() == Some("input"))
            && filter.card_ids.is_empty())
    {
        return Err(CommandError::validation(
            "复习模式、卡片范围、数量或排序无效",
        ));
    }
    let mut paths = std::mem::take(&mut filter.paths);
    if paths.is_empty() {
        paths = context.scope.to_vec();
    }
    for path in &paths {
        scoped(context.scope, path)?;
        context.repository.read(path)?;
    }
    if args["mode"] == "notes" && paths.is_empty() {
        return Err(CommandError::validation("指定笔记复习需要选择笔记"));
    }
    let data = json!({
        "mode":filter.mode, "paths":paths, "includeAll":filter.mode == "notes",
        "cardIds":filter.card_ids, "order":filter.order, "limit":filter.limit,
        "practiceOnly":practice
    });
    let title = if practice {
        "仅练习"
    } else {
        "正式复习"
    };
    Ok(ToolOutcome {
        value: json!({"status":"waitingForUser"}),
        message: Some(block("review", title, data)),
        pause: true,
        generation: None,
        images: Vec::new(),
    })
}

/// 拆卡准备必须异步执行：要读取真实笔记并复核 Vault 快照，占位实现只声明契约。
pub(super) fn generate_sync(_: &ToolContext<'_>, _: &Value) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("拆卡准备必须异步执行"))
}

/// 进入拆卡模式：只做准备与校验，生成调用由 Agent 循环在同一 turn 内驱动。
pub(super) fn enter_generation<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        // 范围在后端执行阶段复核，模型不能借准备读取范围外的笔记。
        scoped(context.scope, string(args, "path"))?;
        let mut prepared = context
            .learning
            .prepare(string(args, "path"), string(args, "kind"))
            .await?;
        let generation = prepared.session.configure(&mut prepared.input, args)?;
        Ok(ToolOutcome {
            value: json!({
                "ok": true,
                "mode": "cardGeneration",
                "generation": generation,
                "path": prepared.path,
                "kind": prepared.kind,
                "instruction": "已进入拆卡模式：先用 read_generation_material 分页读取固定材料快照，再用 plan_cards 提交考点与 sourceRange 行范围；有效条目保留，错误仅修正对应 itemId。emit_card 按 itemId 落地，不要重复抄写原文，最后 finish_generation 结束。"
            }),
            generation: Some(prepared),
            ..Default::default()
        })
    })
}

/// 词典工具必须走异步端口，同步占位只用于满足注册表结构。
pub(super) fn dictionary_sync(_: &ToolContext<'_>, _: &Value) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("词典查询必须异步执行"))
}

/// 批量查词复用生成流程的严格校验、截断与未命中占位。
pub(super) fn lookup_dictionary<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let content = resolve_lookup_result(context.dictionary, args)
            .await
            .content;
        let parsed = serde_json::from_str::<Value>(&content).unwrap_or_else(|_| {
            json!({"ok":false,"error":{"code":"DICTIONARY_ERROR","message":"词典结果解析失败"}})
        });
        if parsed["ok"].as_bool() != Some(true) {
            // 错误码只允许生成流程已知的两个静态值，正文不能构造任意码。
            let code = match parsed["error"]["code"].as_str() {
                Some("INVALID_SCHEMA") => "INVALID_SCHEMA",
                _ => "DICTIONARY_ERROR",
            };
            let message = parsed["error"]["message"]
                .as_str()
                .unwrap_or("词典查询失败")
                .to_string();
            return Err(CommandError::new(code, message));
        }
        let words = args["words"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        let _ = context
            .repository
            .learning_words(context.scope, None, &words);
        Ok(ToolOutcome {
            value: parsed,
            ..Default::default()
        })
    })
}

/// 单词组创建必须走异步端口（写入后要同步卡片），同步占位只满足注册表结构。
pub(super) fn create_word_group_sync(
    _: &ToolContext<'_>,
    _: &Value,
) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("单词组创建必须异步执行"))
}

/// 创建单词组：先确认没有同名文件，再按提交字段构造文档、写盘并物化卡片。
pub(super) fn create_word_group<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let path = string(args, "path");
        scoped(context.scope, path)?;
        context.write_scope.check_create(path)?;
        ensure_word_group_path(path)?;
        let entries = word_group_entries(args)?;
        if context.word_groups.load(path).await?.is_some() {
            return Err(CommandError::new(
                "AGENT_NOTE_CONFLICT",
                "同名单词组已存在，请改用 update_word_group",
            ));
        }
        let document = word_group::build_document(None, &entries)?;
        write_word_group(context, path, None, &document, None).await
    })
}

/// 单词组更新必须走异步端口（写入后要同步卡片），同步占位只满足注册表结构。
pub(super) fn update_word_group_sync(
    _: &ToolContext<'_>,
    _: &Value,
) -> Result<ToolOutcome, CommandError> {
    Err(CommandError::validation("单词组更新必须异步执行"))
}

/// 更新单词组：必须提交刚读取的 hash；按单词沿用旧页 id，保住复习历史。
pub(super) fn update_word_group<'a, 'b>(
    context: &'a ToolContext<'b>,
    args: &'a Value,
) -> AgentFuture<'a, ToolOutcome> {
    Box::pin(async move {
        let path = string(args, "path");
        scoped(context.scope, path)?;
        context.write_scope.check_edit(path)?;
        ensure_word_group_path(path)?;
        let expected = string(args, "expectedHash");
        if expected.is_empty() {
            return Err(CommandError::validation("必须提交刚读取的 expectedHash"));
        }
        let (update, content) = crate::structured_update::parse(args, "words")?;
        let entries = word_group_entries(&content)?;
        let existing = match context.word_groups.load(path).await? {
            Some(content) => {
                if args["missingCardPolicy"] == "delete" {
                    super::confirmation::check_source(&content, expected)?;
                }
                word_group::parse(&content)?
            }
            None => {
                return Err(CommandError::new(
                    "WORD_GROUP_NOT_FOUND",
                    "单词组不存在，请先用 create_word_group 创建",
                ))
            }
        };
        let document = word_group::update_document(Some(&existing), &entries, &update)?;
        if args["missingCardPolicy"] == "delete" {
            super::confirmation::pages(context, path, &existing.words, &document.words, |page| {
                (&page.id, page.trashed, &page.word)
            })
            .await?;
        }
        write_word_group(context, path, Some(&existing), &document, Some(expected)).await
    })
}

/// 写入单词组：领域构造 → 写盘（含可撤销记录）→ 同步检索索引与卡片。
///
/// 顺序契约：写盘失败不会留下卡片；卡片同步失败时文件已保存，错误码提示可重试。
async fn write_word_group(
    context: &ToolContext<'_>,
    path: &str,
    existing: Option<&word_group::WordGroupDocument>,
    document: &word_group::WordGroupDocument,
    expected: Option<&str>,
) -> Result<ToolOutcome, CommandError> {
    let content = word_group::serialize(document)?;
    let change = context
        .repository
        .change(context.operation, path, &content, expected)?;
    context.word_groups.sync(path, &content).await?;
    let added = document
        .words
        .iter()
        .filter(|page| !existing.is_some_and(|old| old.words.iter().any(|p| p.word == page.word)))
        .map(|page| page.word.as_str())
        .collect::<Vec<_>>();
    let _ = context
        .repository
        .learning_words(context.scope, Some(path), &added);
    let data = json!({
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
    });
    Ok(ToolOutcome {
        value: data.clone(),
        message: Some(block("change", "单词组改动", data)),
        pause: false,
        generation: None,
        images: Vec::new(),
    })
}

/// 查询结果仅走普通工具收据，前端沿用折叠展示。
pub(super) fn get_learning_progress(
    context: &ToolContext<'_>,
    args: &Value,
) -> Result<ToolOutcome, CommandError> {
    Ok(ToolOutcome {
        value: context.repository.query_progress(context.scope, args)?,
        ..Default::default()
    })
}

/// 模型只能建议记忆，保存必须由用户点击明确入口。
pub(super) fn remember(_: &ToolContext<'_>, args: &Value) -> Result<ToolOutcome, CommandError> {
    if string(args, "content").chars().count() > 8000 {
        return Err(CommandError::validation("记忆过长"));
    }
    Ok(ToolOutcome {
        value: json!({"status":"waitingForUser"}),
        message: Some(block("memory", "记忆建议", args.clone())),
        pause: true,
        generation: None,
        images: Vec::new(),
    })
}
