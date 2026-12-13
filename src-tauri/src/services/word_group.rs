//! 单词组用例：新建文件与保存编排。
//!
//! 保存顺序固定为：parse/校验 → 写文件 → upsert 索引 → 同步卡片。
//! 校验失败绝不落盘（保留用户草稿以便修正）；卡片同步失败时文件已保存，
//! 返回可重试的 WORD_GROUP_SYNC_ERROR，前端提示"已保存但卡片同步失败"。

use crate::{
    error::CommandError,
    models::{AppendWordGroupEntryInput, AppendWordGroupResult, NoteFile},
    storage::Storage,
    vaultfs::{documents::DocumentKind, VaultState},
    word_group::{self, WordPage},
};

/// 新建单词组：生成 1 个空页文档并写入文件，返回可打开的文件内容。
///
/// 初始页是草稿不会产生卡片，但仍同步一次：若该路径残留了旧卡片
/// （例如文件被外部删除后重建），可在此清理，避免显示过期卡片。
pub(crate) async fn create(
    vault: &VaultState,
    storage: &Storage,
    folder: &str,
    title: &str,
) -> Result<NoteFile, CommandError> {
    let document = word_group::initial_document();
    let content = word_group::serialize(&document)?;
    let path = vault.create_word_group_file(folder, title, &content)?;
    let (content, mtime) = vault.read_note(&path)?;
    storage.upsert_note_index(&path, &content, mtime).await?;
    // 空文档同步只会删除残留卡片；失败不影响新建结果，记日志即可。
    if let Err(error) = storage.sync_word_group_cards(&path, &document) {
        eprintln!("WORD_GROUP_CREATE_SYNC_ERROR(detail): {error} path={path}");
    }
    Ok(NoteFile {
        title: crate::vaultfs::documents::title_from_path(&path),
        path,
        content,
        mtime,
    })
}

/// 保存单词组：先校验再落盘，随后同步索引与卡片，返回新修改时间。
pub(crate) async fn save(
    vault: &VaultState,
    storage: &Storage,
    path: &str,
    content: &str,
) -> Result<i64, CommandError> {
    if DocumentKind::of_path(path) != Some(DocumentKind::WordGroup) {
        return Err(CommandError::validation("不是单词组文件"));
    }
    // 非法 JSON、版本过高与结构校验失败都在写盘前拒绝。
    let document = word_group::parse(content)?;
    let mtime = vault.write_note(path, content)?;
    storage.upsert_note_index(path, content, mtime).await?;
    if let Err(error) = storage.sync_word_group_cards(path, &document) {
        eprintln!("WORD_GROUP_SYNC_ERROR(detail): {error} path={path}");
        return Err(CommandError::new(
            "WORD_GROUP_SYNC_ERROR",
            "单词组已保存，但卡片同步失败，请重试",
        ));
    }
    Ok(mtime)
}

/// 向指定（或默认「生词本.qword」）单词组安全追加一个词条并同步卡片。
///
/// 契约：按单词忽略大小写去重，已存在时直接返回 duplicate=true 而不产生重复页；
/// 若目标组只有 1 个初始空白草稿页，则直接复用该页避免留空页。
pub(crate) async fn append_entry(
    vault: &VaultState,
    storage: &Storage,
    input: AppendWordGroupEntryInput,
) -> Result<AppendWordGroupResult, CommandError> {
    let word = input.word.trim();
    if word.is_empty() {
        return Err(CommandError::validation("单词不能为空"));
    }
    let target_path = resolve_or_create_target(vault, storage, &input).await?;
    let (raw, _mtime) = vault.read_note(&target_path)?;
    let mut document = word_group::parse(&raw)?;
    let key = word.to_lowercase();
    if document
        .words
        .iter()
        .any(|page| page.word.trim().to_lowercase() == key)
    {
        return Ok(AppendWordGroupResult {
            title: crate::vaultfs::documents::title_from_path(&target_path),
            path: target_path,
            added: false,
            duplicate: true,
        });
    }
    let page = WordPage {
        id: word_group::new_id(),
        word: word.to_string(),
        phonetic: input.phonetic.trim().to_string(),
        meaning: input.meaning.trim().to_string(),
        example: input.example.trim().to_string(),
        ..WordPage::default()
    };
    let reuse_single_empty = document.words.len() == 1
        && !document.words[0].archived
        && !document.words[0].trashed
        && document.words[0].word.trim().is_empty()
        && document.words[0].meaning.trim().is_empty();
    if reuse_single_empty {
        let reused_id = document.words[0].id.clone();
        document.words[0] = WordPage {
            id: reused_id,
            ..page
        };
    } else {
        document.words.push(page);
    }
    let serialized = word_group::serialize(&document)?;
    save(vault, storage, &target_path, &serialized).await?;
    Ok(AppendWordGroupResult {
        title: crate::vaultfs::documents::title_from_path(&target_path),
        path: target_path,
        added: true,
        duplicate: false,
    })
}

/// 定位目标 .qword；未指定路径时复用或新建「生词本.qword」。
async fn resolve_or_create_target(
    vault: &VaultState,
    storage: &Storage,
    input: &AppendWordGroupEntryInput,
) -> Result<String, CommandError> {
    if let Some(path) = input
        .target_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        if DocumentKind::of_path(path) != Some(DocumentKind::WordGroup) {
            return Err(CommandError::validation("目标文件必须是 .qword 单词组"));
        }
        return Ok(path.to_string());
    }
    let folder = input.folder.trim().trim_matches('/');
    let default_path = if folder.is_empty() {
        "生词本.qword".to_string()
    } else {
        format!("{folder}/生词本.qword")
    };
    if vault.read_note(&default_path).is_ok() {
        return Ok(default_path);
    }
    let created = create(vault, storage, folder, "生词本").await?;
    Ok(created.path)
}

#[cfg(test)]
#[path = "word_group_tests.rs"]
mod tests;
