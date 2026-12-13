//! 一批操作在独立副本上计算，先验证所有路径与版本，再发布文档、卡片和反向索引。
use super::{
    agent::lock_note_path,
    card_files::{lock_write, require_root},
    card_records::CardRecord,
    cards::CardState,
    now_timestamp, Storage,
};
use crate::{
    error::CommandError,
    vaultfs::{sanitize_agent_document, VaultState},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

mod actions;
mod documents;
#[cfg(test)]
mod tests;
mod transaction;

type Collection = BTreeMap<String, Vec<CardRecord>>;

/// 内容标识不包含时间戳和调度，复习提交不会使用户正在审核的题干失效。
pub(super) fn card_revision(card: &CardRecord) -> u64 {
    let fields = (
        &card.id,
        &card.kind,
        &card.status,
        &card.front,
        &card.back,
        &card.detail,
        &card.example,
        &card.source_ref,
        &card.source,
        &card.original_source,
        &card.aliases,
        &card.rubric_points,
        card.position,
    );
    let digest = Sha256::digest(serde_json::to_vec(&fields).expect("卡片内容只包含可序列化的值"));
    safe_number(&digest)
}

/// 绑定路径和全部卡片（含隐藏项），不能拿分页摘要的局部版本覆盖整篇。
pub(super) fn revision(path: &str, cards: &[CardRecord], text: &str) -> u64 {
    let mut hash = Sha256::new();
    hash.update(path.as_bytes());
    // 预览后笔记插行也必须冲突，旧行号不能悄悄绑定到新段落。
    hash.update(crate::card_generation::note_content_hash(text));
    for card in cards {
        hash.update(card_revision(card).to_be_bytes());
    }
    safe_number(&hash.finalize())
}

/// 取 53 位即可让 JSON 数字在 JavaScript 和 Rust 间无损往返。
fn safe_number(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes[..8].try_into().expect("SHA-256 摘要长度固定")) >> 11
}

/// 路径必须精确命中，撤销中的目的路径也要按当前授权重新检查。
pub(super) fn authorize(path: &str, scope: &[String]) -> Result<(), CommandError> {
    if path.contains("//")
        || path.contains('\\')
        || (!scope.is_empty() && !scope.iter().any(|p| p == path))
        || sanitize_agent_document(path)? != path
    {
        return Err(CommandError::new(
            "AGENT_SCOPE_DENIED",
            "文档不在当前资料范围内",
        ));
    }
    Ok(())
}

/// 并发冲突统一要求重新读取，禁止悄悄改用新版本重试。
fn conflict() -> CommandError {
    CommandError::new(
        "CARD_REVISION_CONFLICT",
        "卡片或文档已变更，请刷新知识库并重新读取卡片版本",
    )
}

/// 同一文档整批使用顶层版本。单题更新也可使用该卡自己的版本。
fn check_revision(
    name: &str,
    args: &Value,
    data: &Collection,
    docs: &BTreeMap<String, String>,
) -> Result<(), CommandError> {
    let path = args["path"].as_str().unwrap_or_default();
    if let Some(expected) = args["expectedRevision"].as_u64() {
        let cards = &data[path];
        // 当前面板持有单卡快照。多人改题期间，旧页面的暂停和回收也不能作用于新题。
        let single_id = match name {
            "update_card" if args.get("source").is_none() => args["cardId"].as_str(),
            "set_card_status" | "delete_card" => args["cardId"].as_str().or_else(|| {
                let ids = args["cardIds"].as_array()?;
                if ids.len() == 1 {
                    ids[0].as_str()
                } else {
                    None
                }
            }),
            _ => None,
        };
        let single = single_id.is_some_and(|id| {
            cards
                .iter()
                .any(|card| card.id == id && expected == card_revision(card))
        });
        if !single && expected != revision(path, cards, &docs[path]) {
            return Err(conflict());
        }
    }
    for op in args["operations"].as_array().into_iter().flatten() {
        if let Some(expected) = op["targetRevision"].as_u64() {
            let target = op["targetPath"]
                .as_str()
                .ok_or_else(|| CommandError::validation("移动需要目标路径"))?;
            if revision(target, &data[target], &docs[target]) != expected {
                return Err(conflict());
            }
        }
    }
    Ok(())
}

impl Storage {
    /// 撤销文档时先复核正文，冲突不能提前清理卡片。归档和回收站的历史同样受保护。
    pub(crate) fn undo_agent_document(
        &self,
        files: &super::agent::AgentFiles,
        id: &str,
    ) -> Result<crate::agent_models::AgentChange, CommandError> {
        use crate::vaultfs::documents::DocumentKind;
        let change = files.get_change(id)?;
        if change.state == "undone" {
            return Ok(change);
        }
        let cards = self.inner.cards.cards_of(&change.path);
        let kind = DocumentKind::of_path(&change.path);
        let structured = matches!(kind, Some(DocumentKind::WordGroup | DocumentKind::CardDeck));
        let created = change.before.is_none() && structured;
        // 撤销追加页时旧文档没有新页，不能让重扫删除已经学习过或手动隐藏的卡片。
        if let Some(text) = change.before.as_deref().filter(|_| structured) {
            let kept: HashSet<String> = match kind {
                Some(DocumentKind::CardDeck) => crate::card_deck::parse(text)?
                    .cards
                    .into_iter()
                    .map(|page| page.id)
                    .collect(),
                Some(DocumentKind::WordGroup) => crate::word_group::parse(text)?
                    .words
                    .into_iter()
                    .map(|page| page.id)
                    .collect(),
                _ => unreachable!(),
            };
            if cards.iter().any(|card| {
                !kept.contains(&card.id)
                    && (card.status != "active"
                        || !card.history.is_empty()
                        || card.review.total_reviews > 0)
            }) {
                return Err(CommandError::new(
                    "AGENT_UNDO_CONFLICT",
                    "新增页面已有复习记录或状态变化，请先保留这些卡片",
                ));
            }
        }
        let result = if structured && !created {
            files.undo_with_cards(id, &self.inner.cards)?
        } else {
            files.undo(id, !created && !cards.is_empty())?
        };
        if created {
            self.inner.cards.detach_note_paths(&change.path)?;
            self.inner.notes.remove(&change.path);
        }
        Ok(result)
    }

    /// 所有入口按规范路径排序后取锁，最后才取卡片锁。临界区不跨 await。
    pub(super) fn edit_cards(
        &self,
        name: &str,
        args: &Value,
        scope: &[String],
        mut paths: Vec<String>,
    ) -> Result<Value, CommandError> {
        let primary = args["path"]
            .as_str()
            .ok_or_else(|| CommandError::validation("缺少文档路径"))?;
        let dry = args["dryRun"] == true;
        let root = {
            let read = self
                .inner
                .cards
                .state
                .read()
                .map_err(|_| CommandError::new("INTERNAL_ERROR", "卡片存储暂时不可用"))?;
            require_root(&read)?
        };
        let vault = VaultState::new();
        vault.set_root(root.clone())?;
        let undo = if name == "undo_card_edit" {
            let undo = transaction::load_undo(&vault, args, primary)?;
            for path in undo.before.keys() {
                authorize(path, scope)?;
            }
            paths = undo.before.keys().cloned().collect();
            Some(undo)
        } else {
            None
        };
        let locks = paths
            .iter()
            .map(|path| lock_note_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let _guards = locks
            .iter()
            .map(|lock| lock.lock().unwrap_or_else(|err| err.into_inner()))
            .collect::<Vec<_>>();
        let mut state = lock_write(&self.inner.cards.state)?;
        if require_root(&state)? != root {
            return Err(conflict());
        }
        let mut before = Collection::new();
        let mut originals = BTreeMap::new();
        for path in &paths {
            let cards = state.notes.get(path).cloned().unwrap_or_default();
            let content = documents::load(&vault, path, &cards)?;
            originals.insert(path.clone(), content);
            before.insert(path.clone(), cards);
        }
        check_revision(name, args, &before, &originals)?;
        let mut after = before.clone();
        let mut changes = Vec::new();
        let mut updated = originals.clone();
        if let Some(undo) = &undo {
            undo.restore(&before, &originals, &mut after, &mut updated)?;
            changes = differences(&before, &after);
        } else {
            let ops = actions::normalize(name, args)?;
            actions::apply(primary, &ops, &originals, &mut after, &mut changes)?;
            for (path, cards) in &mut after {
                if cards != &before[path] {
                    let text = documents::render(path, &originals[path], &before[path], cards)?;
                    updated.insert(path.clone(), text);
                }
            }
        }
        check_ownership(&state, &before, &after)?;
        let old = &before[primary];
        let next = &after[primary];
        let changed = before != after || updated != originals;
        let permanent = name == "delete_card" && args["mode"] == "permanent";
        let plan = transaction::Plan {
            vault: &vault,
            primary,
            before: &before,
            after: &after,
            originals: &originals,
            updated: &updated,
        };
        if dry {
            plan.validate()?;
            describe_changes(&before, &after, &mut changes);
        }
        let undo_id = if !dry && changed {
            let id = plan.commit(undo.as_ref(), permanent)?;
            for (path, text) in &updated {
                if originals[path] != *text {
                    self.inner.notes.upsert(path, text, now_timestamp());
                }
            }
            publish(&mut state, &after);
            id
        } else {
            None
        };
        let first = args["cardId"]
            .as_str()
            .and_then(|id| old.iter().find(|card| card.id == id));
        Ok(json!({
            "path":primary,"paths":paths,"dryRun":dry,"changed":changed,"applied":changed && !dry,
            "revision":if dry {revision(primary,old,&originals[primary])} else {revision(primary,next,&updated[primary])},"beforeRevision":revision(primary,old,&originals[primary]),
            "beforeCount":count(old, false),"afterCount":count(next, false),
            "activeBefore":count(old, true),"activeAfter":count(next, true),
            "documents":paths.iter().map(|path|json!({"path":path,"beforeCount":count(&before[path],false),
                "afterCount":count(&after[path],false),"revision":if dry {revision(path,&before[path],&originals[path])} else {revision(path,&after[path],&updated[path])}})).collect::<Vec<_>>(),
            "changes":changes,"undoId":undo_id,"id":first.map(|c|&c.id),"kind":first.map(|c|&c.kind),
            "front":first.map(|c|c.front.chars().take(240).collect::<String>())
        }))
    }
}

/// 预览只展示本次发生变化的正文、来源和状态，不复制历史答案或内部调度快照。
fn describe_changes(before: &Collection, after: &Collection, changes: &mut [Value]) {
    let index = |data: &Collection| -> HashMap<String, Value> {
        data.iter().flat_map(|(path, cards)| cards.iter().map(move |card| {
            let mut source = json!(card.source);
            if let Some(anchor) = &card.source {
                source["relation"] = json!(anchor.relation_or_unknown());
            }
            (card.id.clone(), json!({"path":path,"front":card.front,"back":card.back,"detail":card.detail,
                "rubric":card.rubric_points,"source":source,"sourceRef":card.source_ref,"status":card.status}))
        })).collect()
    };
    let prev = index(before);
    let next = index(after);
    for change in changes {
        let id = change["cardId"].as_str().unwrap_or_default();
        let old = prev.get(id).unwrap_or(&Value::Null);
        let new = next.get(id).unwrap_or(&Value::Null);
        let mut fields = json!({});
        for key in [
            "path",
            "front",
            "back",
            "detail",
            "rubric",
            "source",
            "sourceRef",
            "status",
        ] {
            if old[key] == new[key] {
                continue;
            }
            // 同一张卡可在批内多次修改，按最终快照判断，避免把真正的选区变化也折叠掉。
            if key == "source" && old[key].is_object() && new[key].is_object() {
                let mut relabeled = old[key].clone();
                relabeled["relation"] = new[key]["relation"].clone();
                if relabeled == new[key] {
                    fields[key] = json!({"before":{"relation":old[key]["relation"]},
                        "after":{"relation":new[key]["relation"]}});
                    continue;
                }
            }
            fields[key] = json!({"before":old[key],"after":new[key]});
        }
        change["title"] = json!(old["front"]
            .as_str()
            .or_else(|| new["front"].as_str())
            .unwrap_or_default()
            .chars()
            .take(80)
            .collect::<String>());
        change["diff"] = fields;
    }
}

/// 面板可见数与实际参与复习数分开，暂停不等于移除。
fn count(cards: &[CardRecord], active: bool) -> usize {
    cards
        .iter()
        .filter(|c| c.status == "active" || (!active && c.status == "suspended"))
        .count()
}

/// 撤销操作也逐卡报告变动，便于先看影响范围再确认。
fn differences(before: &Collection, after: &Collection) -> Vec<Value> {
    let mut changes = Vec::new();
    for (path, old) in before {
        let next = &after[path];
        for card in old {
            let replacement = next.iter().find(|c| c.id == card.id);
            if replacement != Some(card) {
                changes.push(json!({"action":"undo","path":path,"cardId":card.id,"before":card.status,"after":replacement.map(|c|&c.status)}));
            }
        }
        for card in next
            .iter()
            .filter(|card| !old.iter().any(|c| c.id == card.id))
        {
            changes
                .push(json!({"action":"restore","path":path,"cardId":card.id,"after":card.status}));
        }
    }
    changes
}

/// 防止跨文档 ID 碰撞，尤其不能在撤销移动时覆盖后来已被其他笔记使用的身份。
fn check_ownership(
    state: &CardState,
    before: &Collection,
    after: &Collection,
) -> Result<(), CommandError> {
    let mut ids = HashSet::new();
    for card in after.values().flatten() {
        if !ids.insert(&card.id)
            || state
                .card_note
                .get(&card.id)
                .is_some_and(|owner| !before.contains_key(owner))
            || card.history.iter().any(|h| {
                state
                    .idempotency
                    .get(&h.idempotency_key)
                    .is_some_and(|owner| owner != &card.id)
            })
        {
            return Err(conflict());
        }
    }
    Ok(())
}

/// 发布只在全部文件成功替换后发生，移动同样迁移反向索引和原有幂等键。
fn publish(state: &mut CardState, after: &Collection) {
    for path in after.keys() {
        if let Some(cards) = state.notes.remove(path) {
            for card in cards {
                state.card_note.remove(&card.id);
                for entry in card.history {
                    state.idempotency.remove(&entry.idempotency_key);
                }
            }
        }
    }
    for (path, cards) in after {
        for card in cards {
            state.card_note.insert(card.id.clone(), path.clone());
            for entry in &card.history {
                state
                    .idempotency
                    .insert(entry.idempotency_key.clone(), card.id.clone());
            }
        }
        if !cards.is_empty() {
            state.notes.insert(path.clone(), cards.clone());
        }
    }
}
