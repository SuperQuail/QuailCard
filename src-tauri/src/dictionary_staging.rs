//! Android 内置 ECDICT 词典落盘前的校验与原子提交。
//!
//! APK 里的 `asset://localhost/ecdict.db` 只是 Android asset，不是 SQLite
//! 可以直接打开的普通文件。这里只处理已经落到临时路径的数据库；Android
//! 资产搬运由后台 Kotlin 插件完成，本模块在普通 Rust 线程中做长度、SQL 与
//! rename 校验，因此可以在宿主机测试。

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::{
    fmt,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags, OptionalExtension};

/// ECDICT 1.0.28 SQLite 文件的精确字节数；更新词典时须同步更新文件名与版本常量。
pub(crate) const ECDICT_BYTES: u64 = 851_288_064;
/// 应用数据目录下已提交词典的版本化文件名；词典内容更换时递增版本。
pub(crate) const ANDROID_DICTIONARY_FILE: &str = "ecdict-v1.db";
/// APK assets 中由 Tauri Map 资源映射得到的词典文件名。
pub(crate) const ANDROID_DICTIONARY_ASSET: &str = "ecdict.db";
/// 后台复制过程中使用的临时文件后缀；始终与被替换文件同目录。
const STAGING_SUFFIX: &str = ".tmp";

/// 词典准备失败的原因；只用于后端日志与测试，不直接暴露给前端。
#[derive(Debug)]
pub(crate) enum DictionaryStageError {
    /// 文件创建、写入或同步失败。
    Io(io::Error),
    /// 落盘字节数与随包词典版本固定值不一致。
    InvalidLength { expected: u64, actual: u64 },
    /// SQLite 无法打开或以 ECDICT 查询契约读取。
    InvalidDatabase { detail: String },
}

impl fmt::Display for DictionaryStageError {
    /// 输出可写入后端日志的具体原因，不包含面向前端的原始错误。
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "IO error: {error}"),
            Self::InvalidLength { expected, actual } => {
                write!(
                    formatter,
                    "size mismatch: expected {expected}, got {actual}"
                )
            }
            Self::InvalidDatabase { detail } => write!(formatter, "invalid database: {detail}"),
        }
    }
}

impl std::error::Error for DictionaryStageError {}

impl From<io::Error> for DictionaryStageError {
    /// 保留 IO 原始错误供调用方记录，不把它拼进面向用户的提示。
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// 返回 Android 词典的版本化最终路径；这是应用私有派生数据，不是用户文件。
pub(crate) fn android_dictionary_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir
        .join("dictionary")
        .join(ANDROID_DICTIONARY_FILE)
}

/// 在目标文件同目录生成确定性的临时文件路径，供后台复制和原子替换使用。
pub(crate) fn staging_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(STAGING_SUFFIX);
    PathBuf::from(name)
}

/// 创建词典目录并清掉上次进程崩溃残留的临时文件，返回本次复制路径。
pub(crate) fn prepare_staging_slot(target: &Path) -> io::Result<PathBuf> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let staging = staging_path(target);
    match fs::remove_file(&staging) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(staging)
}

/// 校验长度，确认数据库能够读取 ECDICT 的真实词条，防止半成品进入最终路径。
pub(crate) fn validate_dictionary(
    path: &Path,
    expected_bytes: u64,
) -> Result<(), DictionaryStageError> {
    let actual = fs::metadata(path)?.len();
    if actual != expected_bytes {
        return Err(DictionaryStageError::InvalidLength {
            expected: expected_bytes,
            actual,
        });
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, flags).map_err(|error| {
        DictionaryStageError::InvalidDatabase {
            detail: error.to_string(),
        }
    })?;
    let first_word = connection
        .query_row("SELECT word FROM stardict LIMIT 1", [], |row| {
            row.get::<_, String>(0)
        })
        .optional()
        .map_err(|error| DictionaryStageError::InvalidDatabase {
            detail: error.to_string(),
        })?;
    if first_word.is_none() {
        return Err(DictionaryStageError::InvalidDatabase {
            detail: "stardict 没有词条".to_string(),
        });
    }
    Ok(())
}

/// 校验临时文件、刷盘并把已验证的词典原子提交到目标路径；失败只清理临时文件。
pub(crate) fn commit_staged_dictionary(
    staging: &Path,
    target: &Path,
    expected_bytes: u64,
) -> Result<(), DictionaryStageError> {
    let result = (|| -> Result<(), DictionaryStageError> {
        validate_dictionary(staging, expected_bytes)?;
        let file = OpenOptions::new().write(true).open(staging)?;
        file.sync_all()?;
        drop(file);
        replace_staged_file(staging, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

#[cfg(not(windows))]
/// 在 Android/Linux 上以 rename 原子替换目标，失败时原目标仍保持不变。
fn replace_staged_file(staging: &Path, target: &Path) -> io::Result<()> {
    fs::rename(staging, target)
}

#[cfg(windows)]
/// 宿主机测试中 Windows 不允许 rename 覆盖已有文件，先移除无效旧目标再提交。
fn replace_staged_file(staging: &Path, target: &Path) -> io::Result<()> {
    if target.exists() {
        fs::remove_file(target)?;
    }
    fs::rename(staging, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// 生成本次测试唯一且在结束时整体清理的临时目录。
    fn test_dir() -> PathBuf {
        std::env::temp_dir().join(format!("quailcard-dictionary-stage-{}", Uuid::now_v7()))
    }

    /// 创建带一条词条的合法小 SQLite 词典并返回其字节，供文件校验测试使用。
    fn fixture_dictionary(path: &Path) -> Vec<u8> {
        fs::create_dir_all(path.parent().unwrap()).expect("创建测试词典目录失败");
        let connection = Connection::open(path).expect("创建测试词典失败");
        connection
            .execute_batch(
                "CREATE TABLE stardict (word TEXT NOT NULL);
                 INSERT INTO stardict (word) VALUES ('ephemeral');",
            )
            .expect("初始化测试词典失败");
        drop(connection);
        fs::read(path).expect("读取测试词典字节失败")
    }

    #[test]
    /// 词典路径必须落在 app_data 的 dictionary 子目录并带版本，临时文件要与其同目录。
    fn dictionary_path_is_versioned_and_staging_is_a_sibling() {
        let app_data = Path::new("/app/data");
        let target = android_dictionary_path(app_data);
        assert_eq!(target, app_data.join("dictionary").join("ecdict-v1.db"));
        let staging = staging_path(&target);
        assert_eq!(staging.parent(), target.parent());
        assert_eq!(staging.file_name().unwrap(), "ecdict-v1.db.tmp");
    }

    #[test]
    /// 合法的临时文件经校验和 fsync 后会替换目标，且不会留下临时文件。
    fn valid_staged_dictionary_is_committed_and_replaces_old_target() {
        let dir = test_dir();
        let target = android_dictionary_path(&dir);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"old invalid dictionary").unwrap();
        let fixture_path = dir.join("fixture.db");
        let bytes = fixture_dictionary(&fixture_path);
        let staging = prepare_staging_slot(&target).unwrap();
        fs::write(&staging, &bytes).unwrap();

        commit_staged_dictionary(&staging, &target, bytes.len() as u64).unwrap();

        assert!(validate_dictionary(&target, bytes.len() as u64).is_ok());
        assert!(!staging.exists());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    /// 长度不符时必须拒绝提交、清掉临时文件，且不能留下半成品最终文件。
    fn wrong_length_is_rejected_without_leaving_a_final_file() {
        let dir = test_dir();
        let target = android_dictionary_path(&dir);
        let fixture_path = dir.join("fixture.db");
        let bytes = fixture_dictionary(&fixture_path);
        let staging = prepare_staging_slot(&target).unwrap();
        fs::write(&staging, &bytes).unwrap();

        let result = commit_staged_dictionary(&staging, &target, bytes.len() as u64 + 1);

        assert!(matches!(
            result,
            Err(DictionaryStageError::InvalidLength { .. })
        ));
        assert!(!staging.exists());
        assert!(!target.exists());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    /// 字节数相同但不是可查询 SQLite 的内容也必须拒绝，不能把损坏文件当作词典。
    fn invalid_database_with_expected_length_is_rejected_and_removed() {
        let dir = test_dir();
        let target = android_dictionary_path(&dir);
        let staging = prepare_staging_slot(&target).unwrap();
        let bogus = vec![0x5a_u8; 64];
        fs::write(&staging, &bogus).unwrap();

        let result = commit_staged_dictionary(&staging, &target, bogus.len() as u64);

        assert!(matches!(
            result,
            Err(DictionaryStageError::InvalidDatabase { .. })
        ));
        assert!(!staging.exists());
        assert!(!target.exists());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    /// 校验前必须清除上次崩溃可能留下的临时文件，不能复用未确认的残留内容。
    fn prepare_staging_slot_clears_stale_temporary_file() {
        let dir = test_dir();
        let target = android_dictionary_path(&dir);
        let staging = prepare_staging_slot(&target).unwrap();
        fs::write(&staging, b"stale partial bytes").unwrap();

        let next = prepare_staging_slot(&target).unwrap();

        assert_eq!(next, staging);
        assert!(!next.exists());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    /// 正常已有词典通过校验；长度改变则返回 InvalidLength，不触发数据库查询。
    fn validate_existing_file_checks_exact_length() {
        let dir = test_dir();
        let target = android_dictionary_path(&dir);
        let fixture_path = dir.join("fixture.db");
        let bytes = fixture_dictionary(&fixture_path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, &bytes).unwrap();

        assert!(validate_dictionary(&target, bytes.len() as u64).is_ok());
        assert!(matches!(
            validate_dictionary(&target, bytes.len() as u64 + 1),
            Err(DictionaryStageError::InvalidLength { .. })
        ));
        drop(fs::remove_dir_all(dir));
    }
}
