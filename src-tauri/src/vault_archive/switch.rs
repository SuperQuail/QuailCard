//! Vault 目录的原子替换与崩溃恢复。
//!
//! staging 与 Vault 始终是同一个 app_data_dir 下的兄弟目录，rename 可在
//! 同一卷内原子完成。旧 Vault 在成功激活前保留为 vault.rollback-*；启动时
//! 只要发现 rollback 目录就视为上次切换未提交，恢复旧库（宁可回到旧数据）。

use std::{
    fs,
    path::{Path, PathBuf},
};

use uuid::Uuid;

use super::archive_error;
use crate::error::CommandError;

pub(crate) const IMPORT_PREFIX: &str = "vault.import-";
pub(crate) const ROLLBACK_PREFIX: &str = "vault.rollback-";
pub(crate) const FAILED_PREFIX: &str = "vault.failed-";

/// 生成与 Vault 同级的唯一 staging 目录路径（尚未创建）。
pub(crate) fn new_staging_path(parent: &Path) -> PathBuf {
    parent.join(format!("{IMPORT_PREFIX}{}", Uuid::now_v7()))
}

/// 仅用于测试或启动恢复：列出某个前缀下的目录（不跟随符号链接）。
fn entries_with_prefix(parent: &Path, prefix: &str) -> std::io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

/// 用 staging 目录替换当前 Vault；返回旧 Vault 的 rollback 路径，崩溃/失败时据此回滚。
///
/// 第二步 rename 失败会把 rollback 改回原名；两步都只有目录 rename，不复制数据。
pub(crate) fn swap_vault_dir(
    vault: &Path,
    staging: &Path,
) -> Result<Option<PathBuf>, CommandError> {
    let parent = vault.parent().ok_or_else(|| {
        archive_error("VAULT_ARCHIVE_SWITCH_FAILED", "Vault 目录没有可用的父目录")
    })?;
    let backup = if vault.try_exists().map_err(switch_io_error)? {
        let backup = parent.join(format!("{ROLLBACK_PREFIX}{}", Uuid::now_v7()));
        fs::rename(vault, &backup).map_err(switch_io_error)?;
        Some(backup)
    } else {
        None
    };
    if let Err(error) = fs::rename(staging, vault) {
        eprintln!("VAULT_ARCHIVE_SWAP_ERROR(detail): {error}");
        if let Some(backup) = &backup {
            let _ = fs::rename(backup, vault);
        }
        return Err(archive_error(
            "VAULT_ARCHIVE_SWITCH_FAILED",
            "无法替换当前 Vault，已保留原有数据",
        ));
    }
    Ok(backup)
}

/// 激活失败时把新 Vault 移走、把 rollback 恢复成原 Vault；返回被移走的失败目录。
pub(crate) fn restore_previous_vault(
    vault: &Path,
    backup: Option<&Path>,
) -> Result<Option<PathBuf>, CommandError> {
    let parent = vault.parent().ok_or_else(|| {
        archive_error("VAULT_ARCHIVE_SWITCH_FAILED", "Vault 目录没有可用的父目录")
    })?;
    let mut failed = None;
    if vault.try_exists().map_err(switch_io_error)? {
        let moved = parent.join(format!("{FAILED_PREFIX}{}", Uuid::now_v7()));
        fs::rename(vault, &moved).map_err(switch_io_error)?;
        failed = Some(moved);
    }
    if let Some(backup) = backup {
        if let Err(error) = fs::rename(backup, vault) {
            // 回滚到 backup 失败时，把刚刚移走的新库放回 vault，避免 vault 缺位。
            if let Some(failed) = &failed {
                let _ = fs::rename(failed, vault);
            }
            return Err(switch_io_error(error));
        }
    }
    Ok(failed)
}

/// 成功激活后的提交点：删除旧 Vault 备份，失败仅记日志（下次启动会再清）。
pub(crate) fn commit_backup(backup: Option<&Path>) {
    if let Some(backup) = backup {
        if let Err(error) = fs::remove_dir_all(backup) {
            eprintln!("VAULT_ARCHIVE_BACKUP_CLEANUP_ERROR(detail): {error}");
        }
    }
}

/// 删除失败/临时目录，失败只记日志。
pub(crate) fn discard_dir(path: &Path) {
    if path.try_exists().unwrap_or(false) {
        if let Err(error) = fs::remove_dir_all(path) {
            eprintln!("VAULT_ARCHIVE_DISCARD_ERROR(detail): {error}");
        }
    }
}

/// 启动时恢复被中断的切换并清理 staging/failed 残留。
///
/// rollback 目录表示上一次切换尚未提交（激活成功前不会删除它），因此即使
/// 当前 vault 看起来完整，也优先恢复旧库，避免把未经验证的新库当成结果。
pub(crate) fn recover_interrupted_switches(parent: &Path) -> Result<(), CommandError> {
    if !parent.is_dir() {
        return Ok(());
    }
    let vault = parent.join("vault");
    let rollbacks = entries_with_prefix(parent, ROLLBACK_PREFIX).map_err(switch_io_error)?;
    if let Some(first) = rollbacks.first() {
        let mut moved_current: Option<PathBuf> = None;
        if vault.try_exists().unwrap_or(false) {
            let failed = parent.join(format!("{FAILED_PREFIX}{}", Uuid::now_v7()));
            if let Err(error) = fs::rename(&vault, &failed) {
                eprintln!("VAULT_ARCHIVE_RECOVER_ERROR(detail): {error}");
            } else {
                moved_current = Some(failed);
            }
        }
        if let Err(error) = fs::rename(first, &vault) {
            eprintln!("VAULT_ARCHIVE_RECOVER_ERROR(detail): {error}");
            // rollback 无法就位时把当前库放回，保留两份数据等下次重试。
            if let Some(failed_now) = &moved_current {
                let _ = fs::rename(failed_now, &vault);
            }
        } else if let Some(failed_now) = moved_current {
            discard_dir(&failed_now);
        }
    }
    for leftover in entries_with_prefix(parent, ROLLBACK_PREFIX).unwrap_or_default() {
        if leftover.try_exists().unwrap_or(false) {
            discard_dir(&leftover);
        }
    }
    for leftover in entries_with_prefix(parent, IMPORT_PREFIX).unwrap_or_default() {
        discard_dir(&leftover);
    }
    if vault.is_dir() {
        for leftover in entries_with_prefix(parent, FAILED_PREFIX).unwrap_or_default() {
            discard_dir(&leftover);
        }
    }
    Ok(())
}

/// 目录切换相关 IO 统一转为安全错误并记录细节。
fn switch_io_error(error: std::io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_SWITCH_IO_ERROR(detail): {error}");
    archive_error(
        "VAULT_ARCHIVE_SWITCH_FAILED",
        "无法切换 Vault 数据目录，请稍后重试",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 独立临时目录，Drop 时清理。
    struct Temp(PathBuf);

    impl Temp {
        /// 在系统临时目录创建唯一目录。
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("qc-archive-switch-{}", Uuid::now_v7()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        /// 测试结束后清理，失败忽略。
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    /// 成功 swap 后旧目录移入 rollback，提交会删除它。
    fn swap_and_commit() {
        let temp = Temp::new();
        let vault = temp.0.join("vault");
        let staging = new_staging_path(&temp.0);
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("old.txt"), "old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("new.txt"), "new").unwrap();
        let backup = swap_vault_dir(&vault, &staging).unwrap().unwrap();
        assert!(vault.join("new.txt").is_file());
        assert!(backup.join("old.txt").is_file());
        commit_backup(Some(&backup));
        assert!(!backup.exists());
    }

    #[test]
    /// 恢复旧库会移走新库；启动恢复按 rollback 优先处理未提交切换。
    fn restore_and_recover() {
        let temp = Temp::new();
        let vault = temp.0.join("vault");
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("old.txt"), "old").unwrap();
        let staging = new_staging_path(&temp.0);
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("new.txt"), "new").unwrap();
        let backup = swap_vault_dir(&vault, &staging).unwrap();
        let failed = restore_previous_vault(&vault, backup.as_deref()).unwrap();
        assert!(vault.join("old.txt").is_file());
        let failed = failed.unwrap();
        discard_dir(&failed);
        // 模拟崩溃：无 vault，仅 rollback 残留。
        let rollback = temp.0.join(format!("{ROLLBACK_PREFIX}deadbeef"));
        fs::rename(&vault, &rollback).unwrap();
        recover_interrupted_switches(&temp.0).unwrap();
        assert!(vault.join("old.txt").is_file());
        assert!(!rollback.exists());
    }

    #[test]
    /// 启动恢复会清理未提交的 import staging。
    fn recovery_cleans_staging() {
        let temp = Temp::new();
        let staging = new_staging_path(&temp.0);
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("partial.txt"), "x").unwrap();
        recover_interrupted_switches(&temp.0).unwrap();
        assert!(!staging.exists());
    }
}
