//! 单词组相关命令。
//!
//! 保存复用既有的 write_note（按扩展名委派 services::word_group::save），
//! 这里提供新建单词组、外部词表离线导入与划词收词追加入口，命令层只做参数接收与委派。

use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::{
    dictionary,
    error::CommandError,
    models::{AppendWordGroupEntryInput, AppendWordGroupResult, NoteFile, WordListImportResult},
    services::{word_group, wordlist_import},
    storage::Storage,
    vaultfs::VaultState,
};

/// 在指定文件夹新建单词组文件（1 个空页），返回可打开的文件内容。
#[tauri::command]
pub async fn create_word_group(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    folder: String,
    title: String,
) -> Result<NoteFile, CommandError> {
    word_group::create(vault.inner(), storage.inner(), &folder, &title).await
}

/// 弹出系统文件选择框导入 TXT / CSV / TSV 词表为 .qword 单词组；用户取消返回 None。
///
/// 安全契约：前端不提交任何本地文件路径，目标文件完全由用户在本机对话框中选定，
/// 并受 MAX_WORDLIST_BYTES 硬上限保护。
#[tauri::command]
pub async fn import_word_list(
    app: tauri::AppHandle,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    dictionary: State<'_, dictionary::Dictionary>,
    folder: String,
) -> Result<Option<WordListImportResult>, CommandError> {
    let app_handle = app.clone();
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app_handle
            .dialog()
            .file()
            .add_filter("词表文件", &["txt", "csv", "tsv"])
            .blocking_pick_file()
    })
    .await
    .map_err(|error| {
        eprintln!("IMPORT_WORDLIST_DIALOG_ERROR(detail): {error}");
        CommandError::new("IMPORT_ERROR", "打开词表选择框失败")
    })?;
    let Some(file_path) = chosen else {
        return Ok(None);
    };
    let path = file_path.into_path().map_err(|error| {
        eprintln!("IMPORT_WORDLIST_PATH_ERROR(detail): {error}");
        CommandError::validation("所选词表文件路径无效")
    })?;
    let base_title = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("导入单词组")
        .to_string();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("txt")
        .to_string();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let meta = std::fs::metadata(&path).map_err(|error| {
            eprintln!("IMPORT_WORDLIST_META_ERROR(detail): {error}");
            CommandError::new("IMPORT_ERROR", "无法读取所选词表文件")
        })?;
        if meta.len() as usize > wordlist_import::MAX_WORDLIST_BYTES {
            return Err(CommandError::validation(
                "词表文件超过 4 MiB 上限，请拆分后导入",
            ));
        }
        std::fs::read(&path).map_err(|error| {
            eprintln!("IMPORT_WORDLIST_READ_ERROR(detail): {error}");
            CommandError::new("IMPORT_ERROR", "读取词表文件失败")
        })
    })
    .await
    .map_err(|error| {
        eprintln!("IMPORT_WORDLIST_TASK_ERROR(detail): {error}");
        CommandError::new("IMPORT_ERROR", "读取词表文件失败")
    })??;
    let raw_text = String::from_utf8(bytes)
        .map_err(|_| CommandError::validation("词表文件必须是 UTF-8 编码文本"))?;
    let result = wordlist_import::import_from_text(
        vault.inner(),
        storage.inner(),
        dictionary.inner(),
        &folder,
        &base_title,
        &extension,
        &raw_text,
    )
    .await?;
    Ok(Some(result))
}

/// 向指定（或默认「生词本.qword」）单词组安全追加单个词条并同步卡片。
#[tauri::command]
pub async fn append_word_group_entry(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    input: AppendWordGroupEntryInput,
) -> Result<AppendWordGroupResult, CommandError> {
    word_group::append_entry(vault.inner(), storage.inner(), input).await
}
