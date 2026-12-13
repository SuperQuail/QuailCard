//! 预览只比较固定快照，不生成编辑、删除或复用旧卡 ID 的操作。
use super::{
    card_identity, generation_error, request::Mode, GenerationCallError, GenerationSession,
};
use crate::models::{CardSource, NoteCard};
use serde_json::{json, Value};

impl GenerationSession {
    /// 有选区时只展示完整落在该区间内、仍能对上原文的旧卡。
    pub(super) fn in_scope(&self, card: &NoteCard) -> bool {
        self.scopes.is_empty()
            || self.scopes.iter().any(|scope| {
                card.source.as_ref().is_some_and(|s| {
                    s.from >= scope.from
                        && s.to <= scope.to
                        && crate::card_generation::validate_source(&self.document, s)
                })
            })
    }

    /// 补缺只排除旧卡已覆盖的原文；有精确坐标时不能把另一处同文误判为已覆盖。
    pub(super) fn check_coverage(
        &self,
        source: Option<&CardSource>,
        excerpt: &str,
    ) -> Result<(), GenerationCallError> {
        if self.request.mode != Mode::Supplement
            || self.request.options.avoid_duplicates == Some(false)
        {
            return Ok(());
        }
        let covered = self
            .previous
            .iter()
            .any(|card| match (&card.source, source) {
                (Some(old), Some(new)) => {
                    old.from <= new.from
                        && old.to >= new.to
                        && crate::card_generation::validate_source(&self.document, old)
                }
                _ => card.source_ref.trim() == excerpt.trim(),
            });
        if covered {
            return Err(generation_error(
                "SOURCE_COVERED",
                "旧卡已覆盖该来源，请选择未覆盖的考点或移除该项",
            ));
        }
        Ok(())
    }

    /// MCP 在重新生成时也必须先查看差异，不能通过 finish 直接采纳。
    pub(crate) fn preview_only(&self) -> bool {
        self.request.mode == Mode::Regenerate
    }

    /// 同身份草稿从可采纳集合中分离，前端即使提交其 ID 也不能写入。
    pub(crate) fn draft_preview(&self) -> Value {
        let mut comparisons = Vec::new();
        let mut retained = 0;
        if self.preview_only() {
            let previous: std::collections::HashMap<_, _> = self
                .previous
                .iter()
                .map(|old| (card_identity(&old.kind, &old.front, &old.back), old))
                .collect();
            retained = self
                .previous
                .iter()
                .filter(|old| self.in_scope(old))
                .count();
            for draft in &self.cards {
                let fields = &draft.fields;
                let identity = card_identity(
                    draft.kind.as_deref().unwrap_or_default(),
                    &fields["front"],
                    &fields["back"],
                );
                let Some(old) = previous.get(&identity) else {
                    continue;
                };
                let before = [
                    ("front", old.front.clone()),
                    ("back", old.back.clone()),
                    ("detail", old.detail.clone()),
                    ("example", old.example.clone()),
                    ("aliases", old.aliases.join("、")),
                    ("rubric", old.rubric_points.join("、")),
                    ("source", old.source_ref.clone()),
                ];
                let visible = self.in_scope(old);
                let changes: Vec<_> = before
                    .iter()
                    .filter_map(|(key, value)| {
                        if *key == "source" && self.request.options.attach_source == Some(false) {
                            return None;
                        }
                        let next = fields.get(*key).map_or("", String::as_str).trim();
                        (visible && value.trim() != next)
                            .then(|| json!({"field":key,"before":value,"after":next}))
                    })
                    .collect();
                comparisons.push(json!({"draft":draft,"changes":changes,"outsideScope":!visible}));
            }
        }
        json!({"request":self.request,"retained":retained,"comparisons":comparisons})
    }
}
