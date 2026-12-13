//! 所有卡片入口都转换为相同的有序操作，在私有副本上顺序执行。
use super::{
    super::{card_sources, cards::validate_card_input},
    card_revision, now_timestamp, CardRecord, Collection,
};
use crate::{error::CommandError, models::CardInput, vaultfs::documents::DocumentKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

/// 仅允许删除工具选择永久删除，且必须逐项确认卡片已经在回收站。
pub(super) fn normalize(name: &str, args: &Value) -> Result<Vec<Value>, CommandError> {
    let ops = match name {
        "batch_edit_cards" => args["operations"].as_array().cloned().unwrap_or_default(),
        "update_card" => {
            let mut patch = args.clone();
            let map = patch.as_object_mut().unwrap();
            for key in ["path", "expectedRevision", "dryRun"] {
                map.remove(key);
            }
            patch["action"] = json!("update");
            vec![patch]
        }
        "create_cards" => args["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .cloned()
            .map(|mut op| {
                op["action"] = json!("create");
                op
            })
            .collect(),
        "set_card_status" | "delete_card" => {
            let action = if name == "set_card_status" {
                match args["status"].as_str() {
                    Some("active") => "resume",
                    Some("archived") => "archive",
                    Some("suspended") => "suspend",
                    _ => return Err(CommandError::validation("无效的复习状态")),
                }
            } else {
                match args["mode"].as_str().unwrap_or("trash") {
                    "trash" => "delete",
                    other => other,
                }
            };
            let ids = match (args["cardId"].as_str(), args["cardIds"].as_array()) {
                (Some(id), None) => vec![json!(id)],
                (None, Some(ids)) => ids.clone(),
                _ => {
                    return Err(CommandError::validation(
                        "请提供 cardId 或 cardIds 其中一种",
                    ))
                }
            };
            ids.into_iter()
                .map(|id| json!({"action":action,"cardId":id}))
                .collect()
        }
        _ => return Err(CommandError::validation("不支持该卡片操作")),
    };
    if args["dryRun"] != true
        && args["confirmDelete"] != true
        && ops
            .iter()
            .any(|op| matches!(op["action"].as_str(), Some("delete" | "permanent")))
    {
        return Err(CommandError::new(
            "CARD_DELETE_CONFIRMATION_REQUIRED",
            "删除需要用户明确授权，确认后传 confirmDelete=true",
        ));
    }
    if ops.is_empty() || ops.len() > 200 {
        return Err(CommandError::validation("每批需包含 1 至 200 项操作"));
    }
    Ok(ops)
}

/// 动作不能携带不会被消费的字段，避免模型误以为附带的操作已生效。
fn check_keys(op: &Value, keys: &[&str], patch: bool) -> Result<(), CommandError> {
    if op.as_object().unwrap().keys().any(|key| {
        key != "action"
            && !keys.contains(&key.as_str())
            && !(patch
                && matches!(
                    key.as_str(),
                    "front" | "back" | "detail" | "rubric" | "source"
                ))
    }) {
        return Err(CommandError::validation("该操作包含不适用的字段"));
    }
    Ok(())
}

/// 同一批最多生成两百张新卡，拆分不允许绕开该限制。
pub(super) fn apply(
    path: &str,
    ops: &[Value],
    documents: &BTreeMap<String, String>,
    data: &mut Collection,
    changes: &mut Vec<Value>,
) -> Result<(), CommandError> {
    let mut cards = data.remove(path).ok_or_else(super::conflict)?;
    let text = documents[path].replace("\r\n", "\n");
    let word_group = DocumentKind::of_path(path) == Some(DocumentKind::WordGroup);
    let mut created = 0usize;
    let mut sources = HashSet::new();
    for op in ops {
        let action = op["action"].as_str().unwrap_or_default();
        if word_group
            && !matches!(
                action,
                "suspend" | "resume" | "archive" | "restore" | "delete" | "permanent"
            )
        {
            return Err(CommandError::validation(
                "单词正文请使用 update_word_group 修改",
            ));
        }
        if action == "create" {
            check_keys(op, &["kind"], true)?;
            append(&mut cards, path, &text, op, changes)?;
            created += 1;
            continue;
        }
        let id = op[if action == "merge" {
            "targetCardId"
        } else {
            "cardId"
        }]
        .as_str()
        .ok_or_else(|| CommandError::validation("操作缺少卡片 ID"))?;
        let idx = index(&cards, id)?;
        if (cards[idx].status == "trashed") != matches!(action, "restore" | "permanent") {
            return Err(CommandError::validation(
                "恢复或永久删除只适用于回收站中的卡片，修改前请先恢复",
            ));
        }
        let before = card_revision(&cards[idx]);
        let old = cards[idx].status.clone();
        let mut change = json!({"cardId":id,"action":action,"before":old,"beforeRevision":before});
        match action {
            "update" => {
                check_keys(op, &["cardId"], true)?;
                if op.as_object().unwrap().len() <= 2 {
                    return Err(CommandError::validation("请提供要修改的内容"));
                }
                patch(&mut cards[idx], path, &text, op, true)?;
            }
            "merge" => {
                check_keys(op, &["targetCardId", "sourceCardIds"], true)?;
                let ids = op["sourceCardIds"]
                    .as_array()
                    .ok_or_else(|| CommandError::validation("合并需要来源卡片"))?;
                if op["front"].is_null() || op["back"].is_null() {
                    return Err(CommandError::validation("请提交合并后的题目和答案"));
                }
                patch(&mut cards[idx], path, &text, op, false)?;
                for source_id in ids {
                    let source_id = source_id.as_str().unwrap_or_default();
                    let src = index(&cards, source_id)?;
                    if src == idx
                        || !sources.insert(source_id)
                        || matches!(cards[src].status.as_str(), "archived" | "trashed")
                    {
                        return Err(CommandError::validation(
                            "合并来源必须各不相同、未归档且不含目标题",
                        ));
                    }
                    changes.push(json!({"action":"archive","cardId":source_id,"targetCardId":id,"before":cards[src].status,"after":"archived"}));
                    cards[src].status = "archived".into();
                    cards[src].updated_at = now_timestamp();
                }
            }
            "split" => {
                check_keys(op, &["cardId", "cards"], false)?;
                let children = op["cards"]
                    .as_array()
                    .filter(|list| list.len() >= 2)
                    .ok_or_else(|| CommandError::validation("拆分至少需要两张完整卡片"))?;
                created += children.len() - 1;
                if created > 200 {
                    return Err(CommandError::validation("每批最多新增 200 张"));
                }
                let first = &children[0];
                cards[idx].kind = first["kind"].as_str().unwrap_or_default().into();
                cards[idx].back.clear();
                cards[idx].detail.clear();
                cards[idx].rubric_points.clear();
                cards[idx].example.clear();
                cards[idx].aliases.clear();
                patch(&mut cards[idx], path, &text, first, false)?;
                for child in &children[1..] {
                    append(&mut cards, path, &text, child, changes)?;
                }
            }
            "move" => {
                check_keys(op, &["cardId", "targetPath", "targetRevision"], false)?;
                let target = op["targetPath"]
                    .as_str()
                    .ok_or_else(|| CommandError::validation("请指定目标文档"))?;
                let dest = data
                    .get_mut(target)
                    .ok_or_else(|| CommandError::validation("移动的目标必须是另一篇文档"))?;
                let mut moved = cards.remove(idx);
                if DocumentKind::of_path(target) == Some(DocumentKind::WordGroup) {
                    return Err(CommandError::validation("单词组请使用 update_word_group"));
                }
                // 保留第一篇笔记的来源，跨文档移动永远不能把旧坐标画在新笔记上。
                moved.relocate_source(path, target);
                moved.position = next_position(dest);
                moved.updated_at = now_timestamp();
                change["targetPath"] = json!(target);
                change["after"] = json!(moved.status);
                dest.push(moved);
                changes.push(change);
                continue;
            }
            "permanent" => {
                check_keys(op, &["cardId"], false)?;
                cards.remove(idx);
                change["after"] = Value::Null;
                changes.push(change);
                continue;
            }
            _ => {
                check_keys(op, &["cardId"], false)?;
                match action {
                    "unlink" => {
                        cards[idx].source = None;
                        cards[idx].original_source = None;
                        cards[idx].source_ref.clear();
                    }
                    "resume" | "restore" => cards[idx].status = "active".into(),
                    "suspend" => cards[idx].status = "suspended".into(),
                    "archive" => cards[idx].status = "archived".into(),
                    "delete" => cards[idx].status = "trashed".into(),
                    _ => return Err(CommandError::validation("未知卡片操作")),
                }
            }
        }
        let after = card_revision(&cards[idx]);
        if after != before {
            cards[idx].updated_at = now_timestamp();
        }
        change["after"] = json!(cards[idx].status);
        change["revision"] = json!(after);
        changes.push(change);
    }
    if created > 200 {
        return Err(CommandError::validation("每批最多新增 200 张"));
    }
    data.insert(path.to_owned(), cards);
    Ok(())
}

/// 只搜索当前主文档，禁止由全局索引跳转到另一篇文档。
fn index(cards: &[CardRecord], id: &str) -> Result<usize, CommandError> {
    cards
        .iter()
        .position(|c| c.id == id)
        .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "当前文档下没有这张卡片"))
}

/// 保留现有排序空洞，避免仅因追加而重排旧卡。
fn next_position(cards: &[CardRecord]) -> i64 {
    cards
        .iter()
        .map(|card| card.position)
        .max()
        .unwrap_or(-1)
        .saturating_add(1)
}

/// 身份只由本地生成，预览不会预约永久 ID。
fn append(
    cards: &mut Vec<CardRecord>,
    path: &str,
    text: &str,
    op: &Value,
    changes: &mut Vec<Value>,
) -> Result<(), CommandError> {
    let now = now_timestamp();
    let kind = op["kind"]
        .as_str()
        .ok_or_else(|| CommandError::validation("新增卡片需要指定 kind"))?;
    let mut card = CardRecord {
        id: Uuid::now_v7().to_string(),
        kind: kind.into(),
        position: next_position(cards),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    patch(&mut card, path, text, op, false)?;
    changes.push(json!({"action":"create","cardId":card.id,"after":card.status,"revision":card_revision(&card)}));
    cards.push(card);
    Ok(())
}

/// 仅更新可给已有选区补标。合并目标与拆分首张虽沿用身份，也必须显式提供完整范围才能换源。
fn patch_source(
    card: &mut CardRecord,
    path: &str,
    text: &str,
    source: &Value,
    allow_relabel: bool,
) -> Result<(), CommandError> {
    if DocumentKind::of_path(path) != Some(DocumentKind::Markdown) {
        return Err(CommandError::validation("只能为 Markdown 笔记设置原文来源"));
    }
    if source.get("startLine").is_some() && source.get("endLine").is_some() {
        // 明确重选时只使用当前笔记的行号，沿用移动后重新关联的原有行为。
        let anchor = card_sources::build(path, text, source)?;
        card.source_ref = source["heading"].as_str().unwrap_or(&anchor.excerpt).into();
        card.original_source = None;
        card.source = Some(anchor);
        return Ok(());
    }
    if card.original_source.is_some() {
        return Err(CommandError::validation(
            "来源属于其他文档，无法仅用当前文档版本补标",
        ));
    }
    if !allow_relabel
        || !source
            .as_object()
            .is_some_and(|fields| fields.len() == 1 && fields.contains_key("relation"))
    {
        return Err(CommandError::validation(
            "来源需同时提供 startLine 和 endLine，仅更新已有选区时可单独传 relation",
        ));
    }
    let Some(relation) = source["relation"]
        .as_str()
        .filter(|value| crate::models::CardSource::RELATIONS.contains(value))
    else {
        return Err(CommandError::validation(
            "来源关系必须是 direct、derived、extended 或 unknown",
        ));
    };
    let anchor = card.source.as_mut().ok_or_else(|| {
        CommandError::validation("卡片未关联本篇原文，请提供 startLine 和 endLine")
    })?;
    // 查询可能重定位选区，只读取有效性，不把推导出的行号或上下文写回历史快照。
    if card_sources::describe(path, text, anchor)["stale"] != false {
        return Err(CommandError::validation(
            "原文选区已失效，请核对原文并重新指定 startLine 和 endLine",
        ));
    }
    // 旧卡未标注且审核后仍无法判断时，避免仅为了补默认值产生写盘和撤销记录。
    if anchor.relation_or_unknown() != relation {
        anchor.relation = Some(relation.to_owned());
    }
    Ok(())
}

/// 缺省保留，显式空字符串或空采分点数组可清除对应可选字段。
fn patch(
    card: &mut CardRecord,
    path: &str,
    text: &str,
    op: &Value,
    allow_relabel: bool,
) -> Result<(), CommandError> {
    if let Some(front) = op["front"].as_str() {
        card.front = front.trim().into();
    }
    if let Some(back) = op["back"].as_str() {
        card.back = back.trim().into();
    }
    if let Some(detail) = op["detail"].as_str() {
        card.detail = detail.trim().into();
    }
    if let Some(points) = op["rubric"].as_array() {
        card.rubric_points = points
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|point| !point.is_empty())
            .map(String::from)
            .collect();
    }
    if let Some(source) = op.get("source") {
        patch_source(card, path, text, source, allow_relabel)?;
    }
    validate_card_input(&CardInput {
        id: Some(card.id.clone()),
        note_path: path.into(),
        kind: if card.kind == "ai" {
            "qa".into()
        } else {
            card.kind.clone()
        },
        front: card.front.clone(),
        back: card.back.clone(),
        detail: Some(card.detail.clone()),
        rubric: card.rubric_points.clone(),
        example: Some(card.example.clone()),
        aliases: card.aliases.clone(),
        source: card.source.clone(),
        source_ref: Some(card.source_ref.clone()),
    })
}
