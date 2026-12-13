//! 只在调用方已校验的笔记快照中解析来源。查询不回写笔记或卡片。

use serde::Deserialize;
use serde_json::{json, Value};

use super::{card_records::CardRecord, frontmatter::split_frontmatter, links::utf16_to_byte};
use crate::{
    card_generation::{note_content_hash, validate_source},
    error::CommandError,
    models::CardSource,
};

struct Section<'a> {
    heading: &'a str,
    level: usize,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy)]
struct Block<'a> {
    id: &'a str,
    from: usize,
    to: usize,
}

struct Document<'a> {
    text: &'a str,
    starts: Vec<usize>,
    sections: Vec<Section<'a>>,
    blocks: Vec<Block<'a>>,
    by_id: std::collections::HashMap<&'a str, Option<Block<'a>>>,
    version: std::cell::OnceCell<String>,
}

impl<'a> Document<'a> {
    /// 与大纲采用相同的 ATX 层级范围，跳过 YAML 和围栏内的伪标题。
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let body = split_frontmatter(text).1;
        let mut sections: Vec<Section<'a>> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut fence: Option<&str> = None;
        let mut blocks = Vec::new();
        let mut by_id = std::collections::HashMap::new();
        let mut paragraph = None;
        let mut previous = None;
        for (index, raw) in text.split('\n').enumerate() {
            let from = starts[index].max(body);
            if from > starts[index] + raw.len() {
                continue;
            }
            let line = text[from..starts[index] + raw.len()].trim_end();
            if line.is_empty() {
                paragraph = None;
                continue;
            }
            let prior = previous.take();
            let first = paragraph.take().unwrap_or(from);
            let trimmed = line.trim_start();
            if line.len() - trimmed.len() >= 4 || line.starts_with('\t') {
                continue;
            }
            if let Some(marker) = fence {
                if trimmed.starts_with(marker)
                    && trimmed.trim_start_matches(&marker[..1]).is_empty()
                {
                    fence = None;
                }
                continue;
            }
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let len = trimmed.len() - trimmed.trim_start_matches(&trimmed[..1]).len();
                fence = Some(&trimmed[..len]);
                continue;
            }
            let rest = trimmed.trim_start_matches('#');
            let level = trimmed.len() - rest.len();
            let heading_line = (1..=6).contains(&level) && rest.starts_with([' ', '\t']);
            let to = starts[index] + raw.trim_end_matches('\r').len();
            // 行尾标记仅锚定本行。独占一行的标记锚定紧邻的上一段。
            if let Some((before, id)) = line.rsplit_once('^').filter(|(before, id)| {
                (before.is_empty() || before.ends_with([' ', '\t']))
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }) {
                let span = if before.trim().is_empty() {
                    prior
                } else {
                    Some((from, to))
                };
                let block = span.map(|(from, to)| Block { id, from, to });
                by_id
                    .entry(id)
                    .and_modify(|old| *old = None)
                    .or_insert(block);
                blocks.extend(block);
            } else if !heading_line {
                paragraph = Some(first);
                previous = Some((first, to));
            }
            if !heading_line {
                continue;
            }
            let title = rest.trim_end_matches('#');
            let heading = if title.ends_with([' ', '\t']) {
                title
            } else {
                rest
            }
            .trim();
            if heading.is_empty() {
                continue;
            }
            while let Some(&last) = open.last() {
                if sections[last].level < level {
                    break;
                }
                sections[last].end = index;
                open.pop();
            }
            open.push(sections.len());
            sections.push(Section {
                heading,
                level,
                start: index + 1,
                end: starts.len(),
            });
        }
        Self {
            text,
            starts,
            sections,
            blocks,
            by_id,
            version: Default::default(),
        }
    }

    fn capture(
        &self,
        source: &mut CardSource,
        from: usize,
        version: &str,
    ) -> Result<(), CommandError> {
        let end = from + source.excerpt.len();
        let index = self.blocks.partition_point(|b| b.to <= from);
        let block = self
            .blocks
            .get(index)
            .filter(|b| b.from <= from && end <= b.to);
        let id = block.map(|b| b.id);
        if source
            .block_id
            .as_deref()
            .is_some_and(|given| Some(given) != id)
            || id.is_some_and(|id| !matches!(self.by_id.get(id), Some(Some(_))))
        {
            return Err(CommandError::validation("来源块标记缺失、重复或与选区不符"));
        }
        check_relation(source)?;
        let block_hash = block.map(|b| note_content_hash(&self.text[b.from..b.to]));
        if source
            .source_version
            .as_deref()
            .is_some_and(|saved| saved != version)
            || (source.block_hash.is_some() && source.block_hash != block_hash)
            || source
                .excerpt_hash
                .as_ref()
                .is_some_and(|saved| *saved != note_content_hash(&source.excerpt))
        {
            return Err(CommandError::validation("来源快照已变化，请重新确认原文"));
        }
        source.block_id = id.map(str::to_owned);
        source.block_hash = block_hash;
        source.source_version = Some(version.to_owned());
        source.relation.get_or_insert_with(|| "unknown".into());
        self.annotate(source, from);
        Ok(())
    }

    /// 行间分隔符保留原貌，末行的 CRLF 不进入摘录。
    fn range(&self, start: usize, end: usize) -> Option<(usize, usize)> {
        if start == 0 || end < start || end > self.starts.len() {
            return None;
        }
        let from = self.starts[start - 1];
        let to = self.starts.get(end).map_or(self.text.len(), |next| {
            let before_lf = &self.text[..*next - 1];
            before_lf.strip_suffix('\r').unwrap_or(before_lf).len()
        });
        Some((from, to))
    }

    /// 字节下标仅用于切片，外部始终使用从 1 开始的行号。
    fn line(&self, byte: usize) -> usize {
        self.starts.partition_point(|&start| start <= byte)
    }

    /// 取起始行所属的最深章节，避免用同名标题反查行号。
    fn heading(&self, line: usize) -> Option<&str> {
        let count = self
            .sections
            .partition_point(|section| section.start <= line);
        count.checked_sub(1).map(|i| self.sections[i].heading)
    }

    /// 已验证的选区可只覆盖行内片段，不能扩写为整行。
    fn annotate(&self, source: &mut CardSource, byte: usize) {
        let start = self.line(byte);
        source.start_line = Some(start);
        let end = byte + source.excerpt.len();
        // 旧选区可能恰好结束在下一标题之前，不能把该标题也算作已覆盖。
        let tail = &self.text[end..];
        let ends_before_text = source.excerpt.ends_with('\n')
            && !tail.is_empty()
            && !tail.starts_with('\n')
            && !tail.starts_with("\r\n");
        source.end_line = Some(self.line(if ends_before_text { end - 1 } else { end }));
        if source.heading.is_none() {
            source.heading = self.heading(start).map(str::to_owned);
        }
        source.excerpt_hash = Some(note_content_hash(&source.excerpt));
    }
}

/// 从已确认的字节范围截取上下文，最多检查两侧各 48 个 UTF-16 单元。
fn bind(text: &str, byte: usize, source: &mut CardSource) {
    let before = &text[..byte];
    let after = &text[byte + source.excerpt.len()..];
    source.from = before.encode_utf16().count();
    source.to = source.from + source.excerpt.encode_utf16().count();
    let mut left = 0;
    let mut right = 0;
    source.prefix = before
        .chars()
        .rev()
        .take_while(|c| {
            left += c.len_utf16();
            left <= 48
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    source.suffix = after
        .chars()
        .take_while(|c| {
            right += c.len_utf16();
            right <= 48
        })
        .collect();
}

/// 行范围是唯一的写入依据，调用者提供的摘录和快照信息只能作为校验条件。
pub(crate) fn build(path: &str, text: &str, source: &Value) -> Result<CardSource, CommandError> {
    let input: CardSource = serde_json::from_value(source.clone())
        .map_err(|_| CommandError::validation("来源字段类型无效"))?;
    let doc = Document::new(text);
    let (from, to) = doc
        .range(input.start_line.unwrap_or(0), input.end_line.unwrap_or(0))
        .ok_or_else(|| CommandError::validation("来源需要有效的 startLine 和 endLine 闭区间"))?;
    let excerpt = &text[from..to];
    if excerpt.trim().is_empty() || excerpt.chars().count() > 4_000 {
        return Err(CommandError::validation("来源不能为空或超过 4000 个字符"));
    }
    for field in [&input.heading, &input.block_id, &input.relation]
        .into_iter()
        .flatten()
    {
        if field.trim().is_empty() || field.chars().count() > 4_000 || field.contains(['\r', '\n'])
        {
            return Err(CommandError::validation(
                "来源标注需要非空单行文本，最多 4000 个字符",
            ));
        }
    }
    let mut anchor = CardSource {
        excerpt: excerpt.to_owned(),
        heading: input.heading,
        block_id: input.block_id,
        relation: input.relation,
        ..Default::default()
    };
    bind(text, from, &mut anchor);
    doc.capture(&mut anchor, from, &note_content_hash(text))?;
    if ["path", "notePath"]
        .iter()
        .any(|key| !source[*key].is_null() && source[*key] != path)
        || (source.get("excerpt").is_some() && input.excerpt != excerpt)
        || (source.get("from").is_some() && input.from != anchor.from)
        || (source.get("to").is_some() && input.to != anchor.to)
        || (source.get("prefix").is_some() && !text[..from].ends_with(&input.prefix))
        || (source.get("suffix").is_some() && !text[to..].starts_with(&input.suffix))
        || (input.excerpt_hash.is_some() && input.excerpt_hash != anchor.excerpt_hash)
        || (input.source_version.is_some() && input.source_version != anchor.source_version)
        || (input.block_hash.is_some() && input.block_hash != anchor.block_hash)
    {
        return Err(CommandError::validation("来源与当前笔记不一致"));
    }
    Ok(anchor)
}

/// 写入只接受已知值。缺少标注时不能凭选区存在推断为原题。
fn check_relation(source: &CardSource) -> Result<(), CommandError> {
    if source
        .relation
        .as_deref()
        .is_some_and(|value| !CardSource::RELATIONS.contains(&value))
    {
        return Err(CommandError::validation(
            "来源关系必须是 direct、derived、extended 或 unknown",
        ));
    }
    Ok(())
}

/// 手工选区可能来自尚未落盘的编辑器，只为能核实的快照补齐版本和块。
pub(super) fn capture_manual(
    root: &std::path::Path,
    path: &str,
    anchor: &mut CardSource,
) -> Result<(), CommandError> {
    let text = super::generation_context::read_context_note(root, &root.to_string_lossy(), path);
    match text {
        Ok(text) if validate_source(&text, anchor) => {
            let version = note_content_hash(&text);
            capture_new(&text, &version, std::iter::once(anchor))
        }
        _ if anchor.block_id.is_some() || anchor.source_version.is_some() => {
            Err(CommandError::validation("无法核实来源块或笔记版本"))
        }
        _ => {
            check_relation(anchor)?;
            anchor.relation.get_or_insert_with(|| "unknown".into());
            anchor.excerpt_hash = Some(note_content_hash(&anchor.excerpt));
            Ok(())
        }
    }
}

/// 只在新建来源时调用。采纳批次共用已核验的全文版本和块索引。
pub(super) fn capture_new<'a>(
    text: &str,
    version: &str,
    sources: impl Iterator<Item = &'a mut CardSource>,
) -> Result<(), CommandError> {
    let mut document = None;
    for source in sources {
        if !validate_source(text, source) || source.excerpt.trim().is_empty() {
            return Err(CommandError::validation("选区与笔记不一致"));
        }
        let from = utf16_to_byte(text, source.from)
            .ok_or_else(|| CommandError::validation("来源坐标无效"))?;
        document
            .get_or_insert_with(|| Document::new(text))
            .capture(source, from, version)?;
    }
    Ok(())
}

/// 同时检查重叠命中。显式块内找不到原文时禁止回退到别处的副本。
fn locate(doc: &Document<'_>, source: &CardSource) -> Result<(usize, bool), &'static str> {
    let text = doc.text;
    if source.excerpt.trim().is_empty()
        || source.to.checked_sub(source.from) != Some(source.excerpt.encode_utf16().count())
        || source
            .excerpt_hash
            .as_ref()
            .is_some_and(|hash| *hash != note_content_hash(&source.excerpt))
    {
        return Err("invalid");
    }
    if let Some(id) = source.block_id.as_deref() {
        let block = doc
            .by_id
            .get(id)
            .ok_or("missing")?
            .as_ref()
            .ok_or("ambiguous")?;
        let body = &text[block.from..block.to];
        if source
            .block_hash
            .as_ref()
            .is_some_and(|hash| *hash != note_content_hash(body))
        {
            return Err("changed");
        }
        let offset = body.find(&source.excerpt).ok_or("changed")?;
        if body.rfind(&source.excerpt) != Some(offset) {
            return Err("ambiguous");
        }
        return Ok((block.from + offset, true));
    }
    if source
        .source_version
        .as_ref()
        .is_some_and(|v| v == doc.version.get_or_init(|| note_content_hash(text)))
        && validate_source(text, source)
    {
        return utf16_to_byte(text, source.from)
            .map(|byte| (byte, false))
            .ok_or("invalid");
    }
    let mut first = None;
    let mut multiple = false;
    let mut contextual = None;
    let mut cursor = 0;
    while let Some(offset) = text[cursor..].find(&source.excerpt) {
        let at = cursor + offset;
        multiple |= first.replace(at).is_some();
        if text[..at].ends_with(&source.prefix)
            && text[at + source.excerpt.len()..].starts_with(&source.suffix)
            && contextual.replace(at).is_some()
        {
            return Err("ambiguous");
        }
        cursor = at + source.excerpt.chars().next().ok_or("invalid")?.len_utf8();
    }
    let byte = if multiple {
        contextual.ok_or("ambiguous")?
    } else {
        first.ok_or("missing")?
    };
    Ok((byte, true))
}

/// 新位置需要新上下文，过期时保留历史快照供人工核对。
fn inspect(path: &str, doc: &Document<'_>, source: &CardSource) -> Value {
    let mut current = source.clone();
    let location = locate(doc, source);
    current
        .excerpt_hash
        .get_or_insert_with(|| note_content_hash(&source.excerpt));
    if let Ok((byte, refresh)) = location {
        if refresh {
            bind(doc.text, byte, &mut current);
            if current.from != source.from
                || current.prefix != source.prefix
                || current.suffix != source.suffix
            {
                current.heading = doc.heading(doc.line(byte)).map(str::to_owned);
            }
        }
        doc.annotate(&mut current, byte);
    }
    let mut result = json!(current);
    result["relation"] = json!(source.relation_or_unknown());
    result["path"] = json!(path);
    result["noteId"] = json!(path);
    result["noteIdKind"] = json!("path");
    result["textHash"] = json!(current.excerpt_hash);
    result["linkStatus"] = json!(if location.is_err() { "stale" } else { "linked" });
    result["stale"] = json!(location.is_err());
    result["staleReason"] = json!(location.err());
    result["relocated"] = json!(current.from != source.from);
    result
}

/// 列表与来源查询共用同一套过期判定，避免展示两种坐标。
pub(crate) fn describe(path: &str, text: &str, source: &CardSource) -> Value {
    inspect(path, &Document::new(text), source)
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Query {
    include_excerpt: bool,
    include_uncovered_sections: bool,
    include_stale_cards: bool,
    offset: usize,
    limit: Option<usize>,
}

/// 覆盖范围按全篇有效锚点计算，查询过滤和分页只影响返回的来源列表。
pub(crate) fn report(
    path: &str,
    text: &str,
    cards: &[CardRecord],
    args: &Value,
) -> Result<Value, CommandError> {
    let query: Query = serde_json::from_value(args.clone())
        .map_err(|_| CommandError::validation("来源查询参数类型无效"))?;
    let limit = query.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(CommandError::validation("limit 必须在 1 到 200 之间"));
    }
    let doc = Document::new(text);
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut stale_count = 0usize;
    let mut stale_cards = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    let mut relations = json!({"direct":0,"derived":0,"extended":0,"unknown":0});
    let mut unlinked = 0usize;
    for card in cards {
        if matches!(card.status.as_str(), "archived" | "trashed") {
            continue;
        }
        let Some(source) = &card.source else {
            unlinked += 1;
            continue;
        };
        let mut item = inspect(path, &doc, source);
        let stale = item["stale"] == true;
        if stale {
            stale_count += 1;
            if !query.include_stale_cards {
                continue;
            }
        } else {
            let relation = source.relation_or_unknown();
            relations[relation] = json!(relations[relation].as_u64().unwrap_or_default() + 1);
            starts.push(item["startLine"].as_u64().unwrap() as usize);
            ends.push(item["endLine"].as_u64().unwrap() as usize);
        }
        if total >= query.offset && items.len() < limit {
            item["cardId"] = json!(card.id);
            if let Some(fields) = item.as_object_mut() {
                fields.remove("prefix");
                fields.remove("suffix");
                if !query.include_excerpt {
                    fields.remove("excerpt");
                }
            }
            if stale {
                stale_cards.push(json!({"cardId":card.id, "reason":item["staleReason"]}));
            }
            items.push(item);
        }
        total += 1;
    }
    let offset = query.offset.min(total);
    let next = offset + items.len();
    let mut result = json!({
        "path": path, "sources": items, "total": total, "staleCount": stale_count,
        "noteId":path, "noteIdKind":"path", "linkedCount": starts.len(), "relationCounts":relations,
        "unlinkedCount": unlinked, "offset": offset, "limit": limit,
        "hasMore": next < total, "nextOffset": (next < total).then_some(next),
    });
    if query.include_stale_cards {
        result["staleCards"] = Value::Array(stale_cards);
    }
    // 起止行分别排序，重名章节按各自区间独立统计，每张卡在每个相交章节只计一次。
    starts.sort_unstable();
    ends.sort_unstable();
    let mut uncovered = Vec::new();
    let mut sections = Vec::new();
    for section in &doc.sections {
        let count = starts.partition_point(|&start| start <= section.end)
            - ends.partition_point(|&end| end < section.start);
        let mut info = json!({"heading":section.heading,"level":section.level,
            "startLine":section.start,"endLine":section.end});
        if count == 0 {
            uncovered.push(info.clone());
        }
        info["cardCount"] = json!(count);
        sections.push(info);
    }
    result["sectionCount"] = json!(sections.len());
    result["coveredSectionCount"] = json!(sections.len() - uncovered.len());
    result["uncoveredSectionCount"] = json!(uncovered.len());
    if query.include_uncovered_sections {
        result["sectionCounts"] = Value::Array(sections);
        result["uncoveredSections"] = Value::Array(uncovered);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
