//! 两类结构化文档共用的更新契约。身份只从目标文档解析，缺页永不物理删除。

use crate::error::CommandError;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Default)]
enum MissingPolicy {
    #[default]
    Keep,
    Archive,
    Trash,
}

#[derive(Default)]
pub(crate) struct Update {
    ids: Vec<Option<String>>,
    missing: MissingPolicy,
}

/// 只给更新工具扩展条目身份，创建和追加仍由后端控制身份。
pub(crate) fn properties(key: &str, mut entries: Value) -> Value {
    let fields = &mut entries["items"]["properties"];
    fields["cardId"] =
        json!({"type":"string","description":"目标文档已有页的 id，改写时沿用，新增请省略"});
    if key == "words" {
        fields["pageId"] = json!({"type":"string","description":"cardId 的兼容别名"});
    }
    json!({
        "path": {"type":"string"},
        (key): entries,
        "expectedHash": {"type":"string","description":"刚读取的整份文件哈希"},
        "missingCardPolicy": {"type":"string","enum":["keep","archive","delete"],"default":"keep",
            "description":"作用于整份文档未提交的所有页。默认保留，archive 归档，delete 移入回收站并保留历史"},
        "confirmDelete": {"type":"boolean","description":"仅在用户明确授权删除所有未提交页时传 true"}
    })
}

/// 校验授权并分离更新专用字段，余下内容继续走原有严格条目校验。
pub(crate) fn parse(args: &Value, key: &str) -> Result<(Update, Value), CommandError> {
    let confirmed = match args.get("confirmDelete") {
        None => false,
        Some(Value::Bool(value)) => *value,
        _ => return Err(CommandError::validation("confirmDelete 必须是布尔值")),
    };
    let missing = match args.get("missingCardPolicy") {
        None => MissingPolicy::Keep,
        Some(value) => match value.as_str() {
            Some("keep") => MissingPolicy::Keep,
            Some("archive") => MissingPolicy::Archive,
            Some("delete") if confirmed => MissingPolicy::Trash,
            Some("delete") => {
                return Err(CommandError::validation("删除缺页需 confirmDelete=true"))
            }
            _ => {
                return Err(CommandError::validation(
                    "missingCardPolicy 必须是 keep、archive 或 delete",
                ))
            }
        },
    };
    let mut content = args.clone();
    let items = content
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| CommandError::validation("必须提供条目数组"))?;
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let fields = item
            .as_object_mut()
            .ok_or_else(|| CommandError::validation("条目必须是对象"))?;
        let mut id = fields.remove("cardId");
        if key == "words" {
            if let Some(alias) = fields.remove("pageId") {
                if id.as_ref().is_some_and(|value| value != &alias) {
                    return Err(CommandError::validation("cardId 与 pageId 不一致"));
                }
                id = Some(alias);
            }
        }
        ids.push(match id {
            None => None,
            Some(Value::String(id)) if !id.trim().is_empty() => Some(id),
            _ => return Err(CommandError::validation("cardId 必须是非空字符串")),
        });
    }
    Ok((Update { ids, missing }, content))
}

impl Update {
    /// 预占所有显式身份，避免前面的兼容匹配抢走后续指定的页。
    pub(crate) fn reserve<'a>(
        &self,
        existing: impl Iterator<Item = &'a str>,
    ) -> Result<HashSet<String>, CommandError> {
        let known: HashSet<_> = existing.collect();
        let mut used = HashSet::new();
        for id in self.ids.iter().flatten() {
            if !known.contains(id.as_str()) || !used.insert(id.clone()) {
                return Err(CommandError::validation("cardId 不属于目标文档或重复使用"));
            }
        }
        Ok(used)
    }

    /// 未指定身份的条目由各文档沿用原有匹配规则。
    pub(crate) fn id(&self, index: usize) -> Option<&str> {
        self.ids.get(index).and_then(Option::as_deref)
    }

    /// 缺页保留原内容。回收站优先，归档不能使已删除的页复活。
    pub(crate) fn mark_missing(&self, archived: &mut bool, trashed: &mut bool) {
        match self.missing {
            MissingPolicy::Archive if !*trashed => *archived = true,
            MissingPolicy::Trash => {
                *archived = false;
                *trashed = true;
            }
            _ => {}
        }
    }
}

/// 旧文档缺少标记时沿用现有卡片状态，只有专门的恢复操作可以移出回收站。
pub(crate) fn reconcile_status(status: &mut String, archived: bool, trashed: bool) {
    if trashed {
        *status = "trashed".into();
    } else if archived && status != "trashed" {
        *status = "archived".into();
    }
}

/// 普通页无需写出新字段，保持旧文件的序列化形式。
pub(crate) fn is_false(value: &bool) -> bool {
    !value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::word_group::{self, WordGroupEntry};

    #[test]
    /// 非布尔确认、别名冲突、冒用和重复身份都必须拒绝。
    fn invalid_requests_fail_closed() {
        for args in [
            json!({"words":[{}],"missingCardPolicy":"delete"}),
            json!({"words":[{}],"missingCardPolicy":"delete","confirmDelete":false}),
            json!({"words":[{}],"missingCardPolicy":"delete","confirmDelete":"true"}),
            json!({"words":[{}],"missingCardPolicy":"drop"}),
            json!({"words":[{"cardId":"a","pageId":"b"}]}),
            json!({"words":[{"cardId":null}]}),
            json!({"words":[{"cardId":" "}]}),
            json!({"words":[{"cardId":"foreign"}]}),
            json!({"words":[{"cardId":"a"},{"pageId":"a"}]}),
        ] {
            assert!(parse(&args, "words")
                .and_then(|(update, _)| update.reserve(["a"].into_iter()))
                .is_err());
        }
    }

    #[test]
    /// 后提交的显式身份优先，兼容匹配不能抢占；缺页策略不能复活回收站条目。
    fn reserve_explicit_ids_before_matching() {
        let old = word_group::parse(r#"{"words":[{"id":"a","word":"old"},{"id":"b","word":"draft"},{"id":"c","trashed":true}]}"#).unwrap();
        let args = json!({"words":[{}, {"pageId":"a"}], "missingCardPolicy":"archive"});
        let (update, _) = parse(&args, "words").unwrap();
        let entries = ["old", "new"].map(|word| WordGroupEntry {
            word: word.into(),
            ..Default::default()
        });
        let doc = word_group::update_document(Some(&old), &entries, &update).unwrap();
        assert_ne!(doc.words[0].id, "a");
        assert_eq!(doc.words[1].id, "a");
        assert!(doc.words[2].archived);
        assert_eq!(doc.words[3], old.words[2]);
        let text = word_group::serialize(&doc).unwrap();
        assert!(!text.contains("false"));
        assert_eq!(word_group::parse(&text).unwrap(), doc);
    }
}
