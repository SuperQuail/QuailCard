//! Android 专属 Vault 位置与中断切换恢复。
//!
//! Android 只允许应用专属目录：固定为 app_data_dir()/vault，与存放
//! settings.toml/providers.toml/vault.bin 的 app_data_dir 根分开，绝不接受
//! 前端传入的任意路径，也不使用 SAF 目录树或公共存储。

use std::{fs, path::PathBuf};

use tauri::{AppHandle, Manager};

use crate::{error::CommandError, vault_archive::switch::recover_interrupted_switches};

/// Android 固定 Vault 目录名称（位于 app_data_dir 下的子目录）。
pub(crate) const VAULT_DIR_NAME: &str = "vault";

/// 返回 app_data_dir()/vault 的绝对路径；不创建目录。
pub(crate) fn vault_dir(app: &AppHandle) -> Result<PathBuf, CommandError> {
    let base = app.path().app_data_dir().map_err(|error| {
        eprintln!("ANDROID_VAULT_PATH_ERROR(detail): {error}");
        CommandError::new("VAULT_PATH_UNAVAILABLE", "无法定位应用专属存储目录")
    })?;
    Ok(base.join(VAULT_DIR_NAME))
}

/// 返回 app_data_dir() 根目录（切换目录 staging/rollback 的父目录）。
pub(crate) fn data_dir(app: &AppHandle) -> Result<PathBuf, CommandError> {
    let base = app.path().app_data_dir().map_err(|error| {
        eprintln!("ANDROID_VAULT_PATH_ERROR(detail): {error}");
        CommandError::new("VAULT_PATH_UNAVAILABLE", "无法定位应用专属存储目录")
    })?;
    Ok(base)
}

/// 启动/进入 Vault 前的恢复：回滚中断切换，清理中转目录和缓存残留。
pub(crate) fn recover(app: &AppHandle) -> Result<(), CommandError> {
    let base = data_dir(app)?;
    fs::create_dir_all(&base).map_err(|error| {
        eprintln!("ANDROID_VAULT_DATA_DIR_ERROR(detail): {error}");
        CommandError::new("VAULT_PATH_UNAVAILABLE", "无法创建应用专属存储目录")
    })?;
    recover_interrupted_switches(&base)?;
    // 缓存 zip 只是一次操作的中转；进程启动后不再有可用 token，全部清掉。
    if let Ok(cache) = app.path().app_cache_dir() {
        let _ = fs::remove_dir_all(cache.join("vault-import"));
        let _ = fs::remove_dir_all(cache.join("vault-export"));
    }
    Ok(())
}

/// Android 固定 Vault 是否已存在（存在即视为可打开的知识库）。
pub(crate) fn vault_exists(app: &AppHandle) -> Result<bool, CommandError> {
    Ok(vault_dir(app)?.is_dir())
}
