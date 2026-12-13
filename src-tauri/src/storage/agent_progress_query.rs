//! 所有出口共用先过滤后聚合的投影，避免多资料记录从部分匹配泄露。
use super::*;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Recent {
    format_version: u64,
    digest: String,
    summary: String,
}

/// 只聚合相同主题，保留最新停点与历史纠正；原始记录仍可逐条管理。
fn topics(rows: &[LearningRecord]) -> Vec<LearningRecord> {
    let mut recent: Vec<LearningRecord> = Vec::new();
    for row in rows {
        if let Some(latest) = recent
            .iter_mut()
            .find(|r| r.subject == row.subject && r.topic == row.topic)
        {
            if row.kind == "observation" {
                for (target, source) in [
                    (&mut latest.covered, &row.covered),
                    (&mut latest.corrections, &row.corrections),
                    (&mut latest.difficulties, &row.difficulties),
                ] {
                    for item in source {
                        if target.len() < 16 && !target.contains(item) {
                            target.push(item.clone());
                        }
                    }
                }
            }
            if latest.generated_note.is_none() {
                latest.generated_note = row.generated_note.clone();
            }
        } else if recent.len() < 12 {
            recent.push(row.clone());
        }
    }
    recent
}

/// 限制每项长度，避免长答案挤占全部近期主题预算。
fn short(values: &[String]) -> String {
    values
        .iter()
        .take(3)
        .cloned()
        .collect::<Vec<_>>()
        .join("、")
        .chars()
        .take(75)
        .collect()
}

/// 仅包含学习事实，不传文件权限、内部协议或整段历史。
fn summarize(rows: &[LearningRecord]) -> String {
    let mut result = String::new();
    for row in rows.iter().take(8) {
        let mut line = format!(
            "{} {} · {} [{}]",
            row.updated_at, row.subject, row.topic, row.status
        );
        if let Some(r) = &row.review_results {
            line.push_str(&format!(
                " 复习{}张 记得{} 困难{} 忘记{} 剩余{}",
                r.total, r.remembered, r.hard, r.forgot, r.remaining
            ));
        }
        for (label, items) in [
            ("已接触", &row.covered),
            ("薄弱点", &row.difficulties),
            ("纠正", &row.corrections),
            ("下一步", &row.next_steps),
        ] {
            if !items.is_empty() {
                line.push_str(&format!(" {label} {}", short(items)));
            }
        }
        result.push_str(&line);
        result.push('\n');
    }
    result.chars().take(1100).collect()
}

/// 用户可手工修订记录，导出时再次排除明确的隐私提示和常见凭证标记。
fn private_study_text(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "不要记录",
        "不要保存",
        "我的密码",
        "我的手机号",
        "身份证号",
        "密钥是",
        "api key",
        "api_key",
        "apikey",
        "bearer ",
        "密码是",
        "隐私：",
        "私密：",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

impl AgentFiles {
    /// 无范围表示整库；有范围时排除来源不明及混合范围的记录，未授权关联笔记路径不返回。
    fn learning_rows(
        &self,
        data: &Ledger,
        scope: &[String],
    ) -> Result<Vec<LearningRecord>, CommandError> {
        let scope = capture::paths(scope)?;
        let mut rows = self.review_rows(data, &scope)?;
        rows.extend(
            data.records
                .values()
                .filter(|r| {
                    scope.is_empty()
                        || (!r.related_notes.is_empty()
                            && r.related_notes
                                .iter()
                                .all(|p| scope.binary_search(p).is_ok()))
                })
                .cloned(),
        );
        // 重建撤销后按生效版本回退，不能把原位置后来出现的同名文件当成已撤销的笔记。
        let mut linked = BTreeMap::new();
        for row in &mut rows {
            row.generated_note = data.notes.get(&row.session_id).and_then(|path| {
                linked
                    .entry(row.session_id.clone())
                    .or_insert_with(|| {
                        let active = if path.starts_with("学习笔记/") {
                            self.study_base(&row.session_id).ok()?.path
                        } else {
                            self.exists(path).ok()?
                        };
                        (!active.is_empty()
                            && (scope.is_empty() || scope.binary_search(&active).is_ok()))
                        .then_some(active)
                    })
                    .clone()
            });
        }
        rows.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(rows)
    }
    /// 指纹覆盖真实复习结果与用户修订，缓存不可作为授权或事实来源。
    fn cached_summary(&self, recent: &[LearningRecord]) -> Result<String, CommandError> {
        let path = self.vault.safe_path(CACHE)?;
        let digest = hash(&json!(recent).to_string());
        let cached: Option<Recent> =
            envelope::load_json(&path, &CorruptPolicy::BackupAndRegenerate)?;
        if recent.is_empty() {
            if cached.is_some() {
                self.drop_recent()?;
            }
            return Ok(String::new());
        }
        let summary = summarize(recent);
        if !cached.is_some_and(|c| c.digest == digest && c.summary == summary) {
            envelope::save_json(
                &path,
                &Recent {
                    format_version: 1,
                    digest,
                    summary: summary.clone(),
                },
            )?;
        }
        Ok(summary)
    }
    /// 管理界面关闭后仍可查看和清理既有记录，不再产生新摘要。
    pub(crate) fn learning_state(&self, scope: &[String]) -> Result<LearningState, CommandError> {
        let _guard = lock()?;
        let data = self.ledger()?;
        let records = self.learning_rows(&data, scope)?;
        let recent_topics = if data.enabled {
            topics(&records)
        } else {
            vec![]
        };
        let summary = if data.enabled && scope.is_empty() {
            self.cached_summary(&recent_topics)
                .unwrap_or_else(|_| summarize(&recent_topics))
        } else {
            summarize(&recent_topics)
        };
        Ok(LearningState {
            enabled: data.enabled,
            track_words: data.track_words,
            records,
            recent_topics,
            summary,
        })
    }
    /// 与当前问题有关的主题排在最前，保留组内时间顺序。
    pub(in crate::storage::agent) fn recent_learning(
        &self,
        scope: &[String],
        prompt: &str,
    ) -> Result<Option<String>, CommandError> {
        let _guard = lock()?;
        let data = self.ledger()?;
        if !data.enabled {
            return Ok(None);
        }
        let mut rows = self.learning_rows(&data, scope)?;
        let prompt = prompt.to_lowercase();
        rows.sort_by_key(|r| {
            !prompt.contains(&r.topic.to_lowercase()) && !prompt.contains(&r.subject.to_lowercase())
        });
        Ok(Some(summarize(&topics(&rows))))
    }
    /// 只投影本会话知识字段，交由主线程按内容键排除已整理项并分批，避免旧资料反复进入提示词。
    pub(crate) fn study_observations(
        &self,
        session_id: &str,
        scope: &[String],
    ) -> Result<Vec<(String, String, bool)>, CommandError> {
        let _guard = lock()?;
        let data = self.ledger()?;
        if !data.enabled || session_id.is_empty() {
            return Ok(Vec::new());
        }
        let allowed = capture::paths(scope)?;
        // 整理只需当前会话的观察，避免校验单批时连带加载其他会话的笔记与整库复习历史。
        let mut rows = data
            .records
            .values()
            .filter(|row| {
                row.session_id == session_id
                    && (allowed.is_empty()
                        || (!row.related_notes.is_empty()
                            && row
                                .related_notes
                                .iter()
                                .all(|p| allowed.binary_search(p).is_ok())))
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            a.updated_at
                .cmp(&b.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for row in rows {
            if row.id.is_empty()
                || data.deleted.contains(&row.id)
                || row.validate().is_err()
                || row.related_notes.iter().any(|p| self.exists(p).is_err())
            {
                continue;
            }
            // 不带出证据原文、计划、卡片采纳统计、管理路径或内部消息身份。
            let (value, word) = match row.kind.as_str() {
                "word"
                    if data.track_words
                        && row.covered.iter().any(|v| v.starts_with("查询生词 ")) =>
                {
                    (json!({"word":row.topic.trim()}), true)
                }
                "observation" | "session"
                    if !row.covered.is_empty()
                        || !row.difficulties.is_empty()
                        || !row.corrections.is_empty() =>
                {
                    (
                        json!({"observation":{
                            "subject":row.subject,"topic":row.topic,"covered":row.covered,
                            "difficulties":row.difficulties,"corrections":row.corrections
                        }}),
                        false,
                    )
                }
                _ => continue,
            };
            let text = value.to_string();
            let key = hash(&text);
            if private_study_text(&text) || !seen.insert(key.clone()) {
                continue;
            }
            result.push((key, text, word));
        }
        Ok(result)
    }

    /// 先按条件选择行再分页，字段白名单不能向调用者暴露内部身份。
    pub(in crate::storage::agent) fn search_learning(
        &self,
        scope: &[String],
        args: &Value,
    ) -> Result<Value, CommandError> {
        let _guard = lock()?;
        let data = self.ledger()?;
        if !data.enabled {
            return Err(crate::services::agent::learning_observation::disabled());
        }
        crate::services::agent::learning_observation::validate(args, true)?;
        let filter: Filter = serde_json::from_value(args.clone()).map_err(|_| {
            CommandError::new("LEARNING_INVALID_FIELD", "请检查学习查询字段类型及分页范围")
        })?;

        let since = filter.days.map_or(0, |days| now_timestamp() - days * 86400);
        let mut rows = self.learning_rows(&data, scope)?;
        rows.retain(|r| r.updated_at >= since && filter.matches(r));
        let total = rows.len();
        let page = rows
            .into_iter()
            .skip(filter.offset)
            .take(filter.limit.unwrap_or(10))
            .collect::<Vec<_>>();
        let end = filter.offset.saturating_add(page.len());
        let results = page.iter().map(|r| filter.project(r)).collect::<Vec<_>>();
        Ok(json!({"total":total,"nextOffset":(end<total).then_some(end),"results":results}))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Filter {
    subject: String,
    topic: String,
    days: Option<i64>,
    include: Vec<String>,
    limit: Option<usize>,
    offset: usize,
}
impl Filter {
    /// 可按文档名称、题干或错误知识点查找。
    fn matches(&self, r: &LearningRecord) -> bool {
        let topic = self.topic.to_lowercase();
        let contains = |s: &String| s.to_lowercase().contains(&topic);
        let subject = self.subject.to_lowercase();
        (r.subject.to_lowercase().contains(&subject)
            || r.related_notes
                .iter()
                .any(|p| p.to_lowercase().contains(&subject)))
            && (topic.is_empty()
                || contains(&r.topic)
                || r.covered
                    .iter()
                    .chain(&r.difficulties)
                    .chain(&r.evidence)
                    .chain(&r.corrections)
                    .any(contains))
            && (self.include.is_empty()
                || self.include.iter().any(|k| match k.as_str() {
                    "reviewResults" => r.review_results.is_some(),
                    "nextSteps" => !r.next_steps.is_empty(),
                    "covered" => !r.covered.is_empty(),
                    "difficulties" => !r.difficulties.is_empty(),
                    "corrections" => !r.corrections.is_empty(),
                    _ => !r.evidence.is_empty(),
                }))
    }
    /// 按需返回结构化摘要，控制单条长回答和大批次大小。
    fn project(&self, r: &LearningRecord) -> Value {
        let mut out =
            json!({"subject":r.subject,"topic":r.topic,"status":r.status,"updatedAt":r.updated_at});
        for (name, list) in [
            ("covered", &r.covered),
            ("difficulties", &r.difficulties),
            ("corrections", &r.corrections),
            ("evidence", &r.evidence),
            ("nextSteps", &r.next_steps),
        ] {
            if self.include.is_empty() || self.include.iter().any(|k| k == name) {
                out[name] = json!(list
                    .iter()
                    .take(6)
                    .map(|v| v.chars().take(180).collect::<String>())
                    .collect::<Vec<_>>());
            }
        }
        if self.include.is_empty() || self.include.iter().any(|k| k == "reviewResults") {
            out["reviewResults"] = json!(r.review_results);
        }
        out
    }
}
