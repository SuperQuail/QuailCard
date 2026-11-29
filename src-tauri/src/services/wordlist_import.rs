//! 外部词表（TXT / CSV / TSV）离线批量导入生成 .qword 单词组。
//!
//! 契约：前端不提交任意磁盘路径，由命令层弹系统文件选择框读取字节流后交给本模块；
//! 缺失音标或释义的词条使用内置 ECDICT 批量离线补全，最终经 word_group 校验后原子落盘。

use std::collections::HashSet;

use crate::{
    dictionary::{Dictionary, DictionaryEntry},
    error::CommandError,
    models::WordListImportResult,
    storage::Storage,
    vaultfs::VaultState,
    word_group::{
        self, WordGroupEntry, MAX_EXAMPLE_CHARS, MAX_MEANING_CHARS, MAX_PAGES, MAX_PHONETIC_CHARS,
        MAX_WORD_CHARS,
    },
};

/// 单个词表文件的最大字节数（4 MiB），防止恶意或异常超大文件耗尽内存。
pub(crate) const MAX_WORDLIST_BYTES: usize = 4 * 1024 * 1024;

/// 词表解析结果：去重后的词条与跳过的重复条目数。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ParsedWordList {
    pub(crate) entries: Vec<WordGroupEntry>,
    pub(crate) skipped_duplicates: usize,
}

/// 词表导入主流程：解析文本 → ECDICT 批量补全 → 防重名建文件 → 同步索引与卡片。
pub(crate) async fn import_from_text(
    vault: &VaultState,
    storage: &Storage,
    dictionary: &Dictionary,
    folder: &str,
    base_title: &str,
    extension: &str,
    raw_text: &str,
) -> Result<WordListImportResult, CommandError> {
    let parsed = parse_wordlist_text(raw_text, extension)?;
    if parsed.entries.is_empty() {
        return Err(CommandError::validation(
            "词表里没有可导入的单词，请检查文件内容",
        ));
    }
    if parsed.entries.len() > MAX_PAGES {
        return Err(CommandError::validation(format!(
            "单次最多导入 {MAX_PAGES} 个单词，请拆分后分批导入"
        )));
    }
    let (entries, enriched_count) = enrich_entries(dictionary, parsed.entries).await?;
    let document = word_group::build_document(None, &entries)?;
    let content = word_group::serialize(&document)?;
    let title_seed = clean_title_seed(base_title);
    let path = create_unique_word_group(vault, folder, &title_seed, &content)?;
    let (saved_content, mtime) = vault.read_note(&path)?;
    storage
        .upsert_note_index(&path, &saved_content, mtime)
        .await?;
    if let Err(error) = storage.sync_word_group_cards(&path, &document) {
        eprintln!("WORD_LIST_IMPORT_SYNC_ERROR(detail): {error} path={path}");
        return Err(CommandError::new(
            "WORD_GROUP_SYNC_ERROR",
            "词表已导入为单词组，但卡片同步失败，请稍后重试",
        ));
    }
    Ok(WordListImportResult {
        title: crate::vaultfs::documents::title_from_path(&path),
        path,
        imported_count: entries.len(),
        enriched_count,
        skipped_duplicates: parsed.skipped_duplicates,
    })
}

/// 在目标目录创建防重名 .qword 文件：若已有同名则自动顺延 ` (2)`、` (3)`。
fn create_unique_word_group(
    vault: &VaultState,
    folder: &str,
    title_seed: &str,
    content: &str,
) -> Result<String, CommandError> {
    for suffix in 1..=99 {
        let candidate = if suffix == 1 {
            title_seed.to_string()
        } else {
            format!("{title_seed} ({suffix})")
        };
        match vault.create_word_group_file(folder, &candidate, content) {
            Ok(path) => return Ok(path),
            Err(error) if error.code == "VALIDATION_ERROR" && error.message.contains("已存在") =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(CommandError::validation(
        "目标目录下同名单词组过多，请先整理或改名",
    ))
}

/// 清理从文件名推导出的默认标题，兜底为「导入单词组」。
fn clean_title_seed(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| !matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "导入单词组".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

/// 解析 TXT / CSV / TSV 词表文本为去重后的词条列表。
pub(crate) fn parse_wordlist_text(
    raw_text: &str,
    extension: &str,
) -> Result<ParsedWordList, CommandError> {
    let text = raw_text.strip_prefix('\u{feff}').unwrap_or(raw_text);
    let ext = extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let delimiter = detect_delimiter(text, &ext);
    let rows = match delimiter {
        Some('\t') => parse_tsv_rows(text),
        Some(',') => parse_csv_rows(text),
        _ => parse_plain_lines(text),
    };
    if rows.is_empty() {
        return Ok(ParsedWordList {
            entries: Vec::new(),
            skipped_duplicates: 0,
        });
    }
    let (column_map, start_index) = detect_header_columns(&rows[0]);
    let mut seen: HashSet<String> = HashSet::new();
    let mut entries = Vec::new();
    let mut skipped_duplicates = 0usize;
    for row in rows.iter().skip(start_index) {
        let Some(entry) = map_row_to_entry(row, &column_map) else {
            continue;
        };
        let key = entry.word.to_lowercase();
        if !seen.insert(key) {
            skipped_duplicates += 1;
            continue;
        }
        entries.push(entry);
    }
    Ok(ParsedWordList {
        entries,
        skipped_duplicates,
    })
}

/// 列映射索引：支持表头自动对齐或默认列顺序。
#[derive(Debug, Clone)]
struct ColumnMap {
    word: usize,
    meaning: Option<usize>,
    phonetic: Option<usize>,
    example: Option<usize>,
    from_header: bool,
}

impl Default for ColumnMap {
    fn default() -> Self {
        Self {
            word: 0,
            meaning: Some(1),
            phonetic: Some(2),
            example: Some(3),
            from_header: false,
        }
    }
}

/// 根据扩展名与前几行内容推断分隔符；纯单词表返回 None。
fn detect_delimiter(text: &str, ext: &str) -> Option<char> {
    if ext == "tsv" {
        return Some('\t');
    }
    if ext == "csv" {
        return Some(',');
    }
    let sample: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .take(5)
        .collect();
    if sample.iter().any(|line| line.contains('\t')) {
        return Some('\t');
    }
    if sample.iter().filter(|line| line.contains(',')).count() >= sample.len().max(1).div_ceil(2)
        && sample.iter().any(|line| line.contains(','))
    {
        return Some(',');
    }
    None
}

/// 解析纯文本词表：每行一个词，也宽容支持 `word - 释义` 形式。
fn parse_plain_lines(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((word, meaning)) = line.split_once(" - ") {
            rows.push(vec![word.trim().to_string(), meaning.trim().to_string()]);
        } else {
            rows.push(vec![line.to_string()]);
        }
    }
    rows
}

/// 解析 Tab 分隔词表行。
fn parse_tsv_rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            Some(
                line.split('\t')
                    .map(|cell| cell.trim().to_string())
                    .collect(),
            )
        })
        .collect()
}

/// 轻量 RFC 4180 CSV 解析器：支持双引号包裹字段、字段内逗号/换行与 `""` 转义。
fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => in_quotes = true,
            ',' => {
                current_row.push(field.trim().to_string());
                field.clear();
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                push_csv_row(&mut rows, &mut current_row, &mut field);
            }
            '\n' => push_csv_row(&mut rows, &mut current_row, &mut field),
            other => field.push(other),
        }
    }
    if !field.is_empty() || !current_row.is_empty() {
        push_csv_row(&mut rows, &mut current_row, &mut field);
    }
    rows
}

/// 提交一行 CSV 单元格，跳过空行与 `#` 注释行。
fn push_csv_row(rows: &mut Vec<Vec<String>>, current_row: &mut Vec<String>, field: &mut String) {
    current_row.push(field.trim().to_string());
    field.clear();
    let non_empty = current_row.iter().any(|cell| !cell.is_empty());
    let is_comment = current_row
        .first()
        .is_some_and(|cell| cell.starts_with('#'));
    if non_empty && !is_comment {
        rows.push(std::mem::take(current_row));
    } else {
        current_row.clear();
    }
}

/// 识别可选表头并推导列索引；非表头行返回默认映射且从第 0 行开始读取。
fn detect_header_columns(first_row: &[String]) -> (ColumnMap, usize) {
    let mut word = None;
    let mut meaning = None;
    let mut phonetic = None;
    let mut example = None;
    for (idx, raw) in first_row.iter().enumerate() {
        let key = raw.trim().to_ascii_lowercase();
        match key.as_str() {
            "word" | "term" | "vocabulary" | "english" | "单词" | "词汇" | "英文" => {
                word.get_or_insert(idx);
            }
            "meaning" | "translation" | "definition" | "chinese" | "释义" | "中文" | "翻译"
            | "意思" => {
                meaning.get_or_insert(idx);
            }
            "phonetic" | "ipa" | "pronunciation" | "音标" => {
                phonetic.get_or_insert(idx);
            }
            "example" | "sentence" | "例句" => {
                example.get_or_insert(idx);
            }
            _ => {}
        }
    }
    if let Some(word_col) = word {
        (
            ColumnMap {
                word: word_col,
                meaning,
                phonetic,
                example,
                from_header: true,
            },
            1,
        )
    } else {
        (ColumnMap::default(), 0)
    }
}

/// 把单行单元格按列映射为单词条目，并按 word_group 长度约束安全截断。
fn map_row_to_entry(row: &[String], map: &ColumnMap) -> Option<WordGroupEntry> {
    let word = row.get(map.word).map(|s| s.trim()).unwrap_or("");
    if word.is_empty() {
        return None;
    }
    let mut meaning = map
        .meaning
        .and_then(|idx| row.get(idx))
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    let mut phonetic = map
        .phonetic
        .and_then(|idx| row.get(idx))
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    let example = map
        .example
        .and_then(|idx| row.get(idx))
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    // 无表头且形如 `word, /ipa/, 释义` 时，自动交换音标列与释义列。
    if !map.from_header && looks_like_phonetic(&meaning) && !phonetic.is_empty() {
        std::mem::swap(&mut meaning, &mut phonetic);
    }
    Some(WordGroupEntry {
        word: truncate_chars(word, MAX_WORD_CHARS),
        phonetic: truncate_chars(&phonetic, MAX_PHONETIC_CHARS),
        meaning: truncate_chars(&meaning, MAX_MEANING_CHARS),
        example: truncate_chars(&example, MAX_EXAMPLE_CHARS),
    })
}

/// 判断字段是否形如 `/.../` 或 `[...]` 音标写法。
fn looks_like_phonetic(value: &str) -> bool {
    let trimmed = value.trim();
    (trimmed.starts_with('/') && trimmed.ends_with('/') && trimmed.len() >= 3)
        || (trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 3)
}

/// 使用内置 ECDICT 批量补全缺失的音标和中文释义，已有内容绝不覆盖。
async fn enrich_entries(
    dictionary: &Dictionary,
    mut entries: Vec<WordGroupEntry>,
) -> Result<(Vec<WordGroupEntry>, usize), CommandError> {
    let words: Vec<String> = entries.iter().map(|entry| entry.word.clone()).collect();
    let looked_up = dictionary.lookup_batch(words).await?;
    let mut enriched = 0usize;
    for (entry, dict) in entries.iter_mut().zip(looked_up) {
        let Some(dict) = dict else {
            continue;
        };
        let mut changed = false;
        if entry.phonetic.trim().is_empty() {
            if let Some(phonetic) = format_phonetic(&dict) {
                entry.phonetic = truncate_chars(&phonetic, MAX_PHONETIC_CHARS);
                changed = true;
            }
        }
        if entry.meaning.trim().is_empty() {
            if let Some(meaning) = format_translation(&dict) {
                entry.meaning = truncate_chars(&meaning, MAX_MEANING_CHARS);
                changed = true;
            }
        }
        if changed {
            enriched += 1;
        }
    }
    Ok((entries, enriched))
}

/// 规整 ECDICT 音标，确保带斜杠包裹。
fn format_phonetic(entry: &DictionaryEntry) -> Option<String> {
    let raw = entry.phonetic.as_deref()?.trim();
    if raw.is_empty() {
        return None;
    }
    let inner = raw
        .trim_matches('/')
        .trim_matches('[')
        .trim_matches(']')
        .trim();
    if inner.is_empty() {
        None
    } else {
        Some(format!("/{inner}/"))
    }
}

/// 规整 ECDICT 中文释义：将字面量 `\n` 换为真实换行并去掉空行。
fn format_translation(entry: &DictionaryEntry) -> Option<String> {
    let raw = entry.translation.as_deref()?;
    let cleaned = raw
        .replace("\\n", "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// 按字符数截断，保证永远不会切坏 UTF-8 边界。
fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::testutil;

    #[test]
    /// 解析纯文本词表并跳过空行、注释与大小写重复项。
    fn parses_plain_txt_and_deduplicates() {
        let raw = "\u{feff}# 考研词表\n\nephemeral\nEphemeral\nubiquitous - 无处不在的\n";
        let parsed = parse_wordlist_text(raw, "txt").expect("解析纯文本失败");
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.skipped_duplicates, 1);
        assert_eq!(parsed.entries[0].word, "ephemeral");
        assert_eq!(parsed.entries[1].word, "ubiquitous");
        assert_eq!(parsed.entries[1].meaning, "无处不在的");
    }

    #[test]
    /// 解析带表头与双引号逗号的 CSV 词表。
    fn parses_csv_with_header_and_quotes() {
        let raw = "单词,音标,释义,例句\nephemeral,/ɪˈfemərəl/,\"短暂的, 转瞬即逝的\",\"Life is \"\"ephemeral\"\", cherish it.\"\n";
        let parsed = parse_wordlist_text(raw, "csv").expect("解析 CSV 失败");
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].word, "ephemeral");
        assert_eq!(parsed.entries[0].phonetic, "/ɪˈfemərəl/");
        assert_eq!(parsed.entries[0].meaning, "短暂的, 转瞬即逝的");
        assert_eq!(
            parsed.entries[0].example,
            "Life is \"ephemeral\", cherish it."
        );
    }

    #[test]
    /// 无表头且第二列为音标时自动识别并交换音标与释义列。
    fn swaps_phonetic_and_meaning_when_headerless() {
        let raw = "abandon\t/əˈbændən/\t放弃\n";
        let parsed = parse_wordlist_text(raw, "tsv").expect("解析 TSV 失败");
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].phonetic, "/əˈbændən/");
        assert_eq!(parsed.entries[0].meaning, "放弃");
    }

    #[tokio::test]
    /// 端到端离线导入：使用内置 ECDICT 自动补齐音标与释义，落盘 .qword 并物化听写卡。
    async fn imports_wordlist_with_ecdict_enrichment_and_materializes_cards() {
        let (storage, _config, vault_dir) = testutil::test_storage().await;
        let vault = VaultState::new();
        vault
            .set_root(vault_dir.path().to_path_buf())
            .expect("设置 Vault 失败");
        let dict = Dictionary::connect_memory_for_test().await;

        let result = import_from_text(
            &vault,
            &storage,
            &dict,
            "考研英语",
            "核心词",
            "txt",
            "ephemeral\nlook up\n",
        )
        .await
        .expect("导入词表失败");

        assert_eq!(result.imported_count, 2);
        assert_eq!(result.enriched_count, 2);
        assert_eq!(result.path, "考研英语/核心词.qword");

        let cards = storage
            .list_note_cards(&result.path)
            .await
            .expect("查询卡片失败");
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].back, "ephemeral");
        assert_eq!(cards[0].front, "a. 短暂的");
        assert!(!cards[0].detail.is_empty());

        // 同名再导入自动防重名，不覆盖原文件。
        let second = import_from_text(
            &vault,
            &storage,
            &dict,
            "考研英语",
            "核心词",
            "txt",
            "ephemeral\n",
        )
        .await
        .expect("二次导入应自动顺延编号");
        assert_eq!(second.path, "考研英语/核心词 (2).qword");
    }
}
