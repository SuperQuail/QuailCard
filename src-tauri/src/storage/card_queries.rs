//! 先按文档授权和卡片状态筛选，再分页，最后才展开全文和统计。只为需要的来源读取正文。
use super::{
    agent::AgentFiles,
    card_analytics,
    card_edits::{self, card_revision, revision},
    card_files::require_root,
    card_records::CardRecord,
    card_sources,
    cards::CardState,
    Storage,
};
use crate::{
    ai::tools::spec::ToolEffect,
    error::CommandError,
    services::card_tools,
    vaultfs::{documents::DocumentKind, VaultState},
};
use serde_json::{json, Value};
use std::collections::HashMap;

#[cfg(test)]
mod compact_tests;
mod semantic;
#[cfg(test)]
mod tests;

impl Storage {
    /// 调用端提供会话的真实授权范围，参数中的 paths 只可继续缩小它。
    pub(crate) fn card_tool(
        &self,
        name: &str,
        args: &Value,
        scope: &[String],
    ) -> Result<Value, CommandError> {
        let spec = card_tools::checked(name, args)?;
        let mut paths = Vec::new();
        for path in card_tools::requested_paths(args) {
            card_edits::authorize(path, scope)?;
            paths.push(path.to_owned());
        }
        if spec.effect != ToolEffect::Read {
            return self.edit_cards(name, args, scope, paths);
        }
        if args.get("path").is_some() && args.get("paths").is_some() {
            return Err(CommandError::validation("path 和 paths 仅需提供一种"));
        }
        let state = self
            .inner
            .cards
            .state
            .read()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储暂时不可用"))?;
        let root = require_root(&state)?;
        let files = AgentFiles::new(&root)?;
        if paths.is_empty() {
            if scope.is_empty() {
                let vault = VaultState::new();
                vault.set_root(root)?;
                paths = vault.agent_document_paths()?;
            } else {
                paths = files.validate_selection(scope)?;
            }
        } else {
            paths = files.validate_selection(&paths)?;
        }
        paths.sort();
        paths.dedup();
        match name {
            "get_review_history" | "get_review_stats" => {
                card_analytics::query(name, args, &paths, &state)
            }
            "get_card_sources" => {
                let path = &paths[0];
                if DocumentKind::of_path(path) != Some(DocumentKind::Markdown) {
                    return Err(CommandError::validation("原文覆盖检查需要 Markdown 笔记"));
                }
                let text = note_text(&files, path)?;
                let cards = source_cards(path, &state, scope);
                card_sources::report(path, &text, &cards, args)
            }
            _ => list(name, args, &paths, &state, &files, scope),
        }
    }
}

/// 覆盖统计归到材料所在的笔记。卡片移出后仍要核对持有卡片的文档权限。
fn source_cards(path: &str, state: &CardState, scope: &[String]) -> Vec<CardRecord> {
    let mut result = Vec::new();
    for (owner, cards) in &state.notes {
        if !scope.is_empty() && !scope.contains(owner) {
            continue;
        }
        for card in cards {
            let anchor = match &card.original_source {
                Some(origin) if origin.path == path => &origin.source,
                None if owner == path => &card.source,
                _ => continue,
            };
            result.push(CardRecord {
                id: card.id.clone(),
                status: card.status.clone(),
                source: anchor.clone(),
                ..CardRecord::default()
            });
        }
    }
    result
}

/// 行号和 UTF-16 坐标都基于编辑器换行规范。
fn note_text(files: &AgentFiles, path: &str) -> Result<String, CommandError> {
    Ok(files.read_large(path)?["content"]
        .as_str()
        .unwrap_or_default()
        .replace("\r\n", "\n"))
}

/// 同考点检索先排序再分页，同分时沿用路径和卡片原序。关键词查询只保留当前页。
fn list(
    name: &str,
    args: &Value,
    paths: &[String],
    state: &CardState,
    files: &AgentFiles,
    scope: &[String],
) -> Result<Value, CommandError> {
    let path = args["path"].as_str();
    let full = args["detailLevel"]
        .as_str()
        .map_or(name == "get_cards", |level| level == "full");
    let offset = args["offset"].as_u64().unwrap_or_default() as usize;
    let limit = args["limit"].as_u64().unwrap_or(if full { 20 } else { 50 }) as usize;
    let query = args["query"].as_str().unwrap_or("").trim().to_lowercase();
    let semantic = (args["mode"] == "semantic").then(|| semantic::Query::new(args));
    let mut hits = Vec::new();
    let mut total = 0usize;
    for owner in paths {
        let Some(cards) = state.notes.get(owner) else {
            continue;
        };
        for card in cards {
            if !matches_card(card, args) {
                continue;
            }
            if let Some(search) = &semantic {
                if let Some(hit) = search.best(fields(card, args)) {
                    hits.push((owner, card, Some(hit)));
                }
            } else if query.is_empty()
                || fields(card, args).any(|(_, text)| text.to_lowercase().contains(&query))
            {
                total += 1;
                if total > offset && hits.len() < limit {
                    hits.push((owner, card, None));
                }
            }
        }
    }
    if semantic.is_some() {
        total = hits.len();
        hits.sort_by_key(|(_, _, hit)| std::cmp::Reverse(hit.as_ref().map(|h| h.score)));
    }
    let skip = if semantic.is_some() { offset } else { 0 };
    let mut items = Vec::new();
    let mut texts = HashMap::new();
    let compact = args["compact"] == true;
    let source = source_mode(args, full, compact);
    for (owner, card, hit) in hits.into_iter().skip(skip).take(limit) {
        let mut item = entry(owner, card, args, full, compact);
        if let Some(hit) = hit {
            item["matchEvidence"] = json!(hit);
        }
        if let Some(mode) = source {
            let (origin, label, anchor) = match card.original_source.as_deref() {
                Some(previous) => (&previous.path, &previous.source_ref, &previous.source),
                None => (owner, &card.source_ref, &card.source),
            };
            if origin != owner && card_edits::authorize(origin, scope).is_err() {
                item["linkStatus"] = json!("restricted");
                item["source"] = Value::Null;
            } else {
                // 旧卡的自由文本可能是标签，也可能是整段原文，不能用它补造锚点。
                if mode == SourceMode::Legacy {
                    item["sourceRef"] = json!(label);
                }
                item["source"] = if let Some(anchor) = anchor {
                    if !texts.contains_key(origin.as_str()) {
                        match note_text(files, origin) {
                            Ok(text) => {
                                texts.insert(origin.as_str(), text);
                            }
                            Err(_) if origin != owner => {
                                texts.insert(origin.as_str(), String::new());
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    let mut description =
                        card_sources::describe(origin, &texts[origin.as_str()], anchor);
                    item["linkStatus"] = description["linkStatus"].clone();
                    project_source(&mut description, mode, origin != owner);
                    description
                } else {
                    item["linkStatus"] = json!("unlinked");
                    Value::Null
                };
            }
        }
        items.push(item);
    }
    let start = offset.min(total);
    let end = start + items.len();
    let version = if let Some(owner) = path {
        if !texts.contains_key(owner) {
            texts.insert(owner, note_text(files, owner)?);
        }
        let cards = state
            .notes
            .get(owner)
            .map(Vec::as_slice)
            .unwrap_or_default();
        Some(revision(owner, cards, &texts[owner]))
    } else {
        None
    };
    Ok(
        json!({"path":path,"revision":version,"total":total,"offset":start,"limit":limit,
        "hasMore":end<total,"truncated":end<total,"nextOffset":(end<total).then_some(end),"items":items}),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceMode {
    Legacy,
    Selected { location: bool, excerpt: bool },
}

/// 显式关闭优先于摘录请求，只有未精简且未指定分区的旧调用可读取完整锚点。
fn source_mode(args: &Value, full: bool, compact: bool) -> Option<SourceMode> {
    if args["includeSource"] == false {
        return None;
    }
    let location = wants(args, "source", full, "includeSource");
    let excerpt = wants(args, "sourceExcerpt", false, "");
    if !location && !excerpt {
        return None;
    }
    if !compact && !args["include"].is_array() {
        return Some(SourceMode::Legacy);
    }
    Some(SourceMode::Selected { location, excerpt })
}

/// 只放行定位字段，避免锚点以后新增的上下文随查询泄露或重复输出。
fn project_source(description: &mut Value, mode: SourceMode, cross_document: bool) {
    let SourceMode::Selected { location, excerpt } = mode else {
        return;
    };
    if let Some(fields) = description.as_object_mut() {
        fields.retain(|key, value| match key.as_str() {
            "heading" | "startLine" | "endLine" | "relation" | "stale" => location,
            "blockId" | "staleReason" => location && !value.is_null(),
            "path" => location && cross_document,
            "excerpt" => excerpt,
            _ => false,
        });
    }
}

/// 独立开关优先于分区选择，未指定分区时使用详情级别的默认值。
fn wants(args: &Value, section: &str, default: bool, flag: &str) -> bool {
    args[flag].as_bool().unwrap_or_else(|| {
        args["include"]
            .as_array()
            .map_or(default, |fields| fields.iter().any(|item| item == section))
    })
}

/// 正文版本只用于卡片编辑，调度 version 始终单列；绝不暴露幂等键或判定原文。
fn entry(path: &str, card: &CardRecord, args: &Value, full: bool, compact: bool) -> Value {
    let mut result = json!({"cardId":card.id,"path":path,
        "kind":card.kind,"status":card.status,"revision":card_revision(card),"position":card.position});
    if !compact {
        result["id"] = json!(card.id);
        result["notePath"] = json!(path);
    }
    if wants(args, "content", true, "") {
        // 精简只去掉重复字段，摘要仍按原来的长度显示。
        let uncut = full || args["include"].is_array();
        result["front"] = json!(preview(&card.front, uncut));
        result["back"] = json!(preview(&card.back, uncut));
        if uncut {
            result["aliases"] = json!(card.aliases);
            result["example"] = json!(card.example);
        }
    }
    if wants(args, "detail", full, "") {
        result["detail"] = json!(card.detail);
    }
    if wants(args, "rubric", full, "") {
        result["rubric"] = json!(card.rubric_points);
        if !compact {
            result["rubricPoints"] = json!(card.rubric_points);
        }
    }
    if wants(args, "schedule", full, "") {
        result["schedule"] = json!(card.review);
        if !compact {
            result["schedulerPhase"] = json!(card.review.scheduler_phase);
            result["version"] = json!(card.review.version);
            result["totalReviews"] = json!(card.review.total_reviews);
            result["dueAt"] = json!(card.review.due_at);
            result["intervalDays"] = json!(card.review.interval_days);
        }
    }
    if wants(args, "statistics", false, "includeStats") {
        result["statistics"] = card_analytics::statistics(card);
    }
    result
}

/// 摘要按 Unicode 字符切分，完整模式不截断。
fn preview(value: &str, full: bool) -> String {
    if full || value.chars().nth(240).is_none() {
        return value.into();
    }
    let mut snippet: String = value.chars().take(240).collect();
    snippet.push('…');
    snippet
}

/// 未指定筛选条件时允许全部值。
fn allowed(filter: &Value, value: &str) -> bool {
    filter
        .as_array()
        .is_none_or(|values| values.iter().any(|item| item == value))
}

/// 同考点检索默认只找可复习卡，显式状态沿用维护工具的筛选规则。
fn matches_card(card: &CardRecord, args: &Value) -> bool {
    allowed(&args["cardIds"], &card.id)
        && allowed(&args["kinds"], &card.kind)
        && allowed(&args["status"], &card.status)
        && allowed(&args["statuses"], &card.status)
        && (args["status"].is_array()
            || args["statuses"].is_array()
            || card.status == "active"
            || (args["mode"] != "semantic" && card.status == "suspended"))
}

/// 两种检索均在完整字段上匹配，采分点各自独立，避免拼接产生假命中。
fn fields<'a>(
    card: &'a CardRecord,
    args: &'a Value,
) -> impl Iterator<Item = (&'static str, &'a str)> {
    [
        ("front", card.front.as_str()),
        ("back", card.back.as_str()),
        ("detail", card.detail.as_str()),
    ]
    .into_iter()
    .chain(card.rubric_points.iter().map(|p| ("rubric", p.as_str())))
    .filter(move |(field, _)| allowed(&args["fields"], field))
}
