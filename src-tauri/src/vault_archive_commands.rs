//! Android 专属 Vault 的命令入口：默认库打开、ZIP 导入（两段确认）与导出。
//!
//! 前端只接收不透明 token 与预览统计，从不提交任何本地路径或 content URI；
//! 文件选择、缓存复制、校验、切换与清理全部由后端完成。

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::Mutex,
};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::FilePath;
use uuid::Uuid;

use crate::{
    android_vault,
    commands::{activate_vault, deactivate_vault},
    error::CommandError,
    mcp::McpServerHandle,
    models::{AndroidVaultState, VaultExportResult, VaultImportPreview},
    services::agent_tasks::AgentTasks,
    storage::Storage,
    user_file_access,
    vault_archive::{
        archive_error,
        entry::ArchiveLimits,
        export::{build_export_plan, summarize_plan, write_export_zip},
        import::{extract_archive, inspect_archive, ArchivePreview},
        space::{available_bytes, ensure_space, required_bytes},
        switch::{
            commit_backup, discard_dir, new_staging_path, recover_interrupted_switches,
            restore_previous_vault, swap_vault_dir,
        },
    },
    vaultfs::VaultState,
};

/// 已校验待确认的导入会话；进程内只保留一个，token 一次性。
struct PendingImport {
    token: String,
    zip_path: PathBuf,
    source_name: String,
    preview: ArchivePreview,
}

/// 两段式导入的进程内状态；不持久化，进程重启后残留缓存由启动恢复清理。
#[derive(Default)]
pub struct VaultImportSessions {
    pending: Mutex<Option<PendingImport>>,
}

impl VaultImportSessions {
    /// 用新会话替换旧会话，并顺手删掉旧缓存 zip（避免磁盘无限残留）。
    fn replace(&self, pending: PendingImport) {
        let old = match self.pending.lock() {
            Ok(mut guard) => guard.replace(pending),
            Err(_) => None,
        };
        if let Some(old) = old {
            let _ = fs::remove_file(old.zip_path);
        }
    }

    /// 取消指定 token（不存在或已过期时静默成功，便于 UI 清理）。
    fn cancel(&self, token: &str) -> Option<PathBuf> {
        let mut guard = self.pending.lock().ok()?;
        let matches = guard.as_ref().is_some_and(|pending| pending.token == token);
        if matches {
            guard.take().map(|pending| pending.zip_path)
        } else {
            None
        }
    }

    /// 取走 token 对应的会话；缺 .quailcard 时必须显式允许，否则保留会话等用户确认。
    fn take_for_confirm(
        &self,
        token: &str,
        allow_missing_quailcard: bool,
    ) -> Result<PendingImport, CommandError> {
        let mut guard = self
            .pending
            .lock()
            .map_err(|_| archive_error("VAULT_ARCHIVE_BUSY", "导入会话异常，请重新选择压缩包"))?;
        let matches = guard.as_ref().is_some_and(|pending| pending.token == token);
        if !matches {
            return Err(CommandError::new(
                "VAULT_ARCHIVE_SESSION_EXPIRED",
                "导入会话已失效，请重新选择压缩包",
            ));
        }
        if !allow_missing_quailcard
            && !guard
                .as_ref()
                .is_some_and(|pending| pending.preview.has_quailcard)
        {
            return Err(CommandError::new(
                "VAULT_ARCHIVE_MISSING_QUAILCARD",
                "压缩包内没有 .quailcard，无法恢复卡片与复习历史；确认后仍可导入",
            ));
        }
        Ok(guard.take().expect("已校验存在导入会话"))
    }
}

/// Android 固定 Vault 是否存在（启动时同时恢复中断切换并清理临时缓存）。
#[tauri::command]
pub async fn get_android_vault_state(app: AppHandle) -> Result<AndroidVaultState, CommandError> {
    android_vault::recover(&app)?;
    Ok(AndroidVaultState {
        has_vault: android_vault::vault_exists(&app)?,
    })
}

/// 在应用专属目录新建一个空白 Vault 并打开；已有 Vault 时拒绝覆盖。
#[tauri::command]
pub async fn create_android_vault(
    app: AppHandle,
    agent_tasks: State<'_, AgentTasks>,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
) -> Result<String, CommandError> {
    let dir = android_vault::vault_dir(&app)?;
    if dir.try_exists().map_err(vault_path_error)? {
        return Err(CommandError::validation("应用专属 Vault 已存在"));
    }
    fs::create_dir_all(&dir).map_err(vault_path_error)?;
    let result = activate_vault(
        &app,
        agent_tasks.inner(),
        vault.inner(),
        storage.inner(),
        mcp.inner(),
        dir.clone(),
        false,
    )
    .await;
    if result.is_err() {
        // 只删除本次新建的空目录，避免启动页误以为存在一个可打开 Vault。
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

/// 打开已存在的 Android 应用专属 Vault（不写桌面 recents）。
#[tauri::command]
pub async fn open_android_vault(
    app: AppHandle,
    agent_tasks: State<'_, AgentTasks>,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
) -> Result<String, CommandError> {
    let dir = android_vault::vault_dir(&app)?;
    if !dir.is_dir() {
        return Err(CommandError::new(
            "VAULT_NOT_FOUND",
            "应用专属 Vault 尚不存在，请从 ZIP 导入或新建",
        ));
    }
    activate_vault(
        &app,
        agent_tasks.inner(),
        vault.inner(),
        storage.inner(),
        mcp.inner(),
        dir,
        false,
    )
    .await
}

/// 弹出系统文件选择框，把 zip 复制到缓存并完整校验，返回待确认的预览与 token。
#[tauri::command]
pub async fn prepare_android_vault_import(
    app: AppHandle,
    sessions: State<'_, VaultImportSessions>,
) -> Result<Option<VaultImportPreview>, CommandError> {
    let app_for_pick = app.clone();
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app_for_pick
            .dialog()
            .file()
            .add_filter("QuailCard Vault ZIP", &["zip"])
            .blocking_pick_file()
    })
    .await
    .map_err(|error| task_error("PREPARE_PICK", &error))?;
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let token = Uuid::now_v7().to_string();
    let app_for_prepare = app.clone();
    let token_for_prepare = token.clone();
    let pending = tauri::async_runtime::spawn_blocking(move || {
        prepare_from_selected(&app_for_prepare, &chosen, &token_for_prepare)
    })
    .await
    .map_err(|error| task_error("PREPARE_ARCHIVE", &error))??;
    let preview = VaultImportPreview {
        token,
        source_name: pending.source_name.clone(),
        entry_count: pending.preview.entry_count,
        file_count: pending.preview.file_count,
        total_bytes: pending.preview.total_bytes,
        has_quailcard: pending.preview.has_quailcard,
        legacy_layout: pending.preview.legacy_layout,
    };
    sessions.replace(pending);
    Ok(Some(preview))
}

/// 确认并执行导入：提取 staging → 关闭当前 Vault → 原子换目录 → 重新激活。
///
/// 校验/解压失败不会关闭当前 Vault；激活失败会把旧目录恢复并重新打开。
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri 命令的 State 注入参数无法合并成结构体。
pub async fn confirm_android_vault_import(
    app: AppHandle,
    agent_tasks: State<'_, AgentTasks>,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
    sessions: State<'_, VaultImportSessions>,
    token: String,
    allow_missing_quailcard: bool,
) -> Result<String, CommandError> {
    agent_tasks.ensure_idle()?;
    let pending = sessions.take_for_confirm(&token, allow_missing_quailcard)?;
    let result = confirm_import(
        &app,
        agent_tasks.inner(),
        vault.inner(),
        storage.inner(),
        mcp.inner(),
        &pending,
    )
    .await;
    let _ = fs::remove_file(&pending.zip_path);
    result
}

/// 取消待确认导入，删除缓存 zip。
#[tauri::command]
pub async fn cancel_android_vault_import(
    sessions: State<'_, VaultImportSessions>,
    token: String,
) -> Result<(), CommandError> {
    if let Some(zip_path) = sessions.cancel(&token) {
        let _ = fs::remove_file(zip_path);
    }
    Ok(())
}

/// 把当前 Android Vault 打包为 zip，经系统保存对话框写到用户选中的 content URI。
#[tauri::command]
pub async fn export_android_vault_zip(
    app: AppHandle,
    agent_tasks: State<'_, AgentTasks>,
    vault: State<'_, VaultState>,
) -> Result<Option<VaultExportResult>, CommandError> {
    agent_tasks.ensure_idle()?;
    let root = vault
        .root()?
        .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先打开 Vault 再导出"))?;
    let zip_path = export_cache_path(&app)?;
    let app_for_build = app.clone();
    let root_for_build = root.clone();
    let zip_for_build = zip_path.clone();
    let built = tauri::async_runtime::spawn_blocking(move || {
        build_export_cache(&app_for_build, &root_for_build, &zip_for_build)
    })
    .await
    .map_err(|error| task_error("EXPORT_BUILD", &error))?;
    let summary = match built {
        Ok(summary) => summary,
        Err(error) => {
            let _ = fs::remove_file(&zip_path);
            return Err(error);
        }
    };
    let app_for_dialog = app.clone();
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_file_name("quailcard-vault.zip")
            .add_filter("QuailCard Vault ZIP", &["zip"])
            .blocking_save_file()
    })
    .await
    .map_err(|error| task_error("EXPORT_SAVE_DIALOG", &error))?;
    let Some(chosen) = chosen else {
        let _ = fs::remove_file(&zip_path);
        return Ok(None);
    };
    let app_for_write = app.clone();
    let zip_for_write = zip_path.clone();
    let bytes = summary.total_zip_bytes;
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let mut input = File::open(&zip_for_write).map_err(file_error)?;
        let written = user_file_access::write_from_reader(&app_for_write, &chosen, &mut input)?;
        if written != bytes {
            return Err(archive_error("SAVE_ERROR", "写入 ZIP 时文件不完整"));
        }
        Ok(user_file_access::selected_file_name(
            &app_for_write,
            &chosen,
        ))
    })
    .await
    .map_err(|error| task_error("EXPORT_WRITE", &error))?;
    let _ = fs::remove_file(&zip_path);
    let file_name = saved?;
    Ok(Some(VaultExportResult {
        file_name,
        bytes,
        entries: summary.summary.entry_count,
    }))
}

/// 缓存 zip、打开 ZipArchive 并只读校验，返回待确认会话所需数据。
fn prepare_from_selected(
    app: &AppHandle,
    chosen: &FilePath,
    token: &str,
) -> Result<PendingImport, CommandError> {
    let cache_dir = cache_subdir(app, "vault-import")?;
    let zip_path = cache_dir.join(format!("{token}.zip"));
    let result = (|| -> Result<PendingImport, CommandError> {
        let mut reader = user_file_access::open_for_read(app, chosen).map_err(file_error)?;
        let limits = ArchiveLimits::default();
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&zip_path)
            .map_err(file_error)?;
        let mut buffer = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let read = reader.read(&mut buffer).map_err(file_error)?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > limits.max_archive_bytes {
                return Err(CommandError::new(
                    "VAULT_ARCHIVE_TOO_LARGE",
                    "压缩包大小超过上限，无法导入",
                ));
            }
            output.write_all(&buffer[..read]).map_err(file_error)?;
        }
        output.sync_all().map_err(file_error)?;
        drop(output);
        drop(reader);
        let preview = inspect_archive(&zip_path, &limits)?;
        Ok(PendingImport {
            token: token.to_string(),
            zip_path: zip_path.clone(),
            source_name: user_file_access::selected_file_name(app, chosen),
            preview,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&zip_path);
    }
    result
}

/// 确认阶段：提取到 staging（任何失败都删 staging），再切换并重新激活。
async fn confirm_import(
    app: &AppHandle,
    agent_tasks: &AgentTasks,
    vault: &VaultState,
    storage: &Storage,
    mcp: &McpServerHandle,
    pending: &PendingImport,
) -> Result<String, CommandError> {
    let data_dir = android_vault::data_dir(app)?;
    let vault_dir = android_vault::vault_dir(app)?;
    let staging = new_staging_path(&data_dir);
    let zip_path = pending.zip_path.clone();
    let staging_for_extract = staging.clone();
    let data_for_space = data_dir.clone();
    let archive_bytes = fs::metadata(&zip_path).map_err(file_error)?.len();
    let extracted = tauri::async_runtime::spawn_blocking(move || {
        let available = available_bytes(&data_for_space).map_err(|error| {
            eprintln!("VAULT_ARCHIVE_SPACE_ERROR(detail): {error}");
            archive_error(
                "VAULT_ARCHIVE_NO_SPACE",
                "无法确认设备剩余空间，未导入压缩包",
            )
        })?;
        extract_archive(
            &zip_path,
            &staging_for_extract,
            &ArchiveLimits::default(),
            available,
            archive_bytes,
        )
    })
    .await
    .map_err(|error| task_error("CONFIRM_EXTRACT", &error))?;
    if let Err(error) = extracted {
        discard_dir(&staging);
        return Err(error);
    }

    if let Err(error) = deactivate_vault(app, agent_tasks, vault, storage, mcp).await {
        discard_dir(&staging);
        return Err(error);
    }
    let backup = match swap_vault_dir(&vault_dir, &staging) {
        Ok(backup) => backup,
        Err(error) => {
            discard_dir(&staging);
            // 内存态已按 teardown 清空但目录没换成功：先恢复可能残留的 rollback，
            // 再重新激活原 Vault，避免界面仍显示主视图而后端处于未打开状态。
            let _ = recover_interrupted_switches(&data_dir);
            if vault_dir.is_dir() {
                if let Err(reopen) = activate_vault(
                    app,
                    agent_tasks,
                    vault,
                    storage,
                    mcp,
                    vault_dir.clone(),
                    false,
                )
                .await
                {
                    eprintln!("VAULT_ARCHIVE_REOPEN_FAILED(detail): {reopen}");
                }
            }
            return Err(error);
        }
    };
    match activate_vault(
        app,
        agent_tasks,
        vault,
        storage,
        mcp,
        vault_dir.clone(),
        false,
    )
    .await
    {
        Ok(display) => {
            commit_backup(backup.as_deref());
            Ok(display)
        }
        Err(error) => {
            eprintln!("VAULT_ARCHIVE_ACTIVATE_FAILED(detail): {error}");
            // 激活失败时不再经过 ensure_idle 守卫，直接清掉可能半激活的内存态。
            mcp.stop().await;
            let _ = vault.clear_root();
            let _ = storage.close_vault().await;
            match restore_previous_vault(&vault_dir, backup.as_deref()) {
                Ok(failed) => {
                    if let Some(failed) = failed {
                        discard_dir(&failed);
                    }
                    if backup.is_some() {
                        if let Err(reopen) = activate_vault(
                            app,
                            agent_tasks,
                            vault,
                            storage,
                            mcp,
                            vault_dir.clone(),
                            false,
                        )
                        .await
                        {
                            eprintln!("VAULT_ARCHIVE_REOPEN_FAILED(detail): {reopen}");
                        }
                    }
                    Err(error)
                }
                Err(restore) => {
                    eprintln!("VAULT_ARCHIVE_RESTORE_FAILED(detail): {restore}");
                    Err(restore)
                }
            }
        }
    }
}

/// 导出统计与 zip 字节数；用于确认写入完整。
struct BuiltExport {
    summary: crate::vault_archive::export::ExportSummary,
    total_zip_bytes: u64,
}

/// 在阻塞线程中遍历 Vault、检查空间并写出缓存 zip。
fn build_export_cache(
    _app: &AppHandle,
    root: &std::path::Path,
    zip_path: &std::path::Path,
) -> Result<BuiltExport, CommandError> {
    let plan = build_export_plan(root)?;
    let summary = summarize_plan(&plan)?;
    let cache_parent = zip_path.parent().unwrap_or(root);
    let available = available_bytes(cache_parent).map_err(|error| {
        eprintln!("VAULT_ARCHIVE_SPACE_ERROR(detail): {error}");
        archive_error(
            "VAULT_ARCHIVE_NO_SPACE",
            "无法确认设备剩余空间，未导出压缩包",
        )
    })?;
    ensure_space(required_bytes(0, summary.total_bytes), available)?;
    write_export_zip(zip_path, &plan)?;
    let total_zip_bytes = fs::metadata(zip_path).map_err(file_error)?.len();
    Ok(BuiltExport {
        summary,
        total_zip_bytes,
    })
}

/// 创建 cache 下的专用子目录（仅用于一次操作的瞬时 zip）。
fn cache_subdir(app: &AppHandle, name: &str) -> Result<PathBuf, CommandError> {
    let cache = app.path().app_cache_dir().map_err(|error| {
        eprintln!("VAULT_ARCHIVE_CACHE_DIR_ERROR(detail): {error}");
        CommandError::new("VAULT_ARCHIVE_CACHE_FAILED", "无法使用应用缓存目录")
    })?;
    let directory = cache.join(name);
    fs::create_dir_all(&directory).map_err(file_error)?;
    Ok(directory)
}

/// 为本次导出生成唯一缓存 zip 路径。
fn export_cache_path(app: &AppHandle) -> Result<PathBuf, CommandError> {
    let directory = cache_subdir(app, "vault-export")?;
    Ok(directory.join(format!("{}.zip", Uuid::now_v7())))
}

/// 文件错误统一转换为安全文案。
fn file_error(error: std::io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_FILE_ERROR(detail): {error}");
    CommandError::new("VAULT_ARCHIVE_IO_ERROR", "读取或写入文件失败，请稍后重试")
}

/// 应用专属目录不可用时的安全错误。
fn vault_path_error(error: std::io::Error) -> CommandError {
    eprintln!("ANDROID_VAULT_IO_ERROR(detail): {error}");
    CommandError::new("VAULT_PATH_UNAVAILABLE", "无法访问应用专属存储目录")
}

/// spawn_blocking 的 JoinError 统一转换（任务内部返回的错误已另行处理）。
fn task_error(context: &str, error: &impl std::fmt::Display) -> CommandError {
    eprintln!("VAULT_ARCHIVE_TASK_ERROR({context} detail): {error}");
    CommandError::new("VAULT_ARCHIVE_TASK_FAILED", "操作失败，请稍后重试")
}
