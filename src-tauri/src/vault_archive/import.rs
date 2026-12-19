//! Vault 归档导入：先完整校验中央目录与声明大小，再流式解到 staging。
//!
//! 绝不使用 ZipArchive::extract。所有写路径先经纯字符串校验，再经
//! VaultState::safe_path 二次确认；任何失败都只留下待调用方清理的 staging。

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

use zip::{read::ZipArchive, CompressionMethod};

use super::{
    archive_error,
    entry::{
        detect_layout, is_quailcard_path, normalize_entry_name, payload_relative_path,
        ArchiveEntryName, ArchiveLimits,
    },
    manifest::{parse_manifest, MANIFEST_FILE_NAME},
    space::{ensure_space, required_bytes},
};
use crate::{error::CommandError, vaultfs::VaultState};

/// manifest 本身的读取上限；manifest 只是小 JSON，防止伪造超大 manifest 耗内存。
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// 导入预览与提取结果共用的统计；不包含任何本地路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArchivePreview {
    pub entry_count: u64,
    pub file_count: u64,
    pub total_bytes: u64,
    pub has_quailcard: bool,
    pub legacy_layout: bool,
}

/// 已校验的中央目录条目（尚未解压）。
struct RawEntry {
    name: ArchiveEntryName,
    size: u64,
}

/// 去掉布局前缀后准备写入 staging 的条目。
struct PayloadEntry {
    index: usize,
    relative: String,
    directory: bool,
    size: u64,
}

/// 一次完整分析的结果；entries 的 index 是原 zip 中央目录索引。
struct Analysis {
    payload: Vec<PayloadEntry>,
    preview: ArchivePreview,
}

/// 只读取并校验归档（prepare 阶段用），不写磁盘。
pub(crate) fn inspect_archive(
    zip_path: &Path,
    limits: &ArchiveLimits,
) -> Result<ArchivePreview, CommandError> {
    let mut archive = open_zip(zip_path)?;
    let analysis = analyse(&mut archive, limits)?;
    Ok(analysis.preview)
}

/// 重新校验 zip，确认空间足够后解压到 staging_root；失败会清掉 staging_root。
pub(crate) fn extract_archive(
    zip_path: &Path,
    staging_root: &Path,
    limits: &ArchiveLimits,
    available: u64,
    archive_bytes: u64,
) -> Result<ArchivePreview, CommandError> {
    let mut archive = open_zip(zip_path)?;
    let analysis = analyse(&mut archive, limits)?;
    ensure_space(
        required_bytes(archive_bytes, analysis.preview.total_bytes),
        available,
    )?;
    if staging_root.try_exists().unwrap_or(false) {
        return Err(archive_error(
            "VAULT_ARCHIVE_STAGING_FAILED",
            "无法创建临时解压目录，请稍后重试",
        ));
    }
    fs::create_dir(staging_root).map_err(staging_error)?;
    let result = extract_entries(&mut archive, staging_root, &analysis, limits);
    if let Err(error) = result {
        let _ = fs::remove_dir_all(staging_root);
        return Err(error);
    }
    Ok(analysis.preview)
}

/// 打开缓存 zip；损坏或不是 ZIP 都只返回安全错误。
fn open_zip(zip_path: &Path) -> Result<ZipArchive<File>, CommandError> {
    let file = File::open(zip_path).map_err(|error| {
        eprintln!("VAULT_ARCHIVE_OPEN_ERROR(detail): {error}");
        archive_error("VAULT_ARCHIVE_INVALID", "无法打开 Vault 压缩包")
    })?;
    ZipArchive::new(file).map_err(zip_read_error)
}

/// 中央目录完整分析：头一致性、重复、路径、类型、限额、布局与 manifest。
fn analyse(
    archive: &mut ZipArchive<File>,
    limits: &ArchiveLimits,
) -> Result<Analysis, CommandError> {
    if archive.is_empty() {
        return Err(archive_error("VAULT_ARCHIVE_EMPTY", "Vault 压缩包是空的"));
    }
    if archive.len() > limits.max_entries {
        return Err(too_many_entries());
    }
    // 重复名会让 validate_header_consistency 报“header inconsistency”，先单独给出准确错误码。
    if archive.has_duplicate_names() {
        return Err(duplicate_error());
    }
    archive
        .validate_header_consistency()
        .map_err(zip_read_error)?;
    let mut raw = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(zip_read_error)?;
        if file.encrypted() {
            return Err(unsupported_error());
        }
        if file.is_symlink() {
            return Err(archive_error(
                "VAULT_ARCHIVE_SYMLINK",
                "压缩包内含符号链接，不能导入",
            ));
        }
        let raw_name = std::str::from_utf8(file.name_raw()).map_err(|_| path_invalid())?;
        let mut name = normalize_entry_name(raw_name, limits)?;
        name.directory = name.directory || file.is_dir();
        if let Some(mode) = file.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                return Err(unsupported_error());
            }
        }
        if !matches!(
            file.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err(unsupported_error());
        }
        let size = file.size();
        if size > limits.max_entry_bytes {
            return Err(entry_too_large());
        }
        raw.push(RawEntry { name, size });
    }

    let manifest_index = raw
        .iter()
        .position(|entry| !entry.name.directory && entry.name.path == MANIFEST_FILE_NAME);
    let layout = detect_layout(
        &raw.iter()
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>(),
        manifest_index.is_some(),
    );
    if let Some(index) = manifest_index {
        // manifest 的声明大小先挡住，再限制实际读取长度，避免伪造大清单。
        if raw[index].size > MAX_MANIFEST_BYTES {
            return Err(manifest_invalid());
        }
        let file = archive.by_index(index).map_err(zip_read_error)?;
        let mut bytes = Vec::new();
        file.take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(read_io_error)?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(manifest_invalid());
        }
        parse_manifest(&bytes)?;
    }

    let mut payload = Vec::with_capacity(raw.len());
    let mut total_bytes = 0u64;
    for (index, entry) in raw.iter().enumerate() {
        if Some(index) == manifest_index {
            continue;
        }
        let Some(relative) = payload_relative_path(&layout, &entry.name)? else {
            continue;
        };
        // 去前缀后的路径再次验证，避免布局剥离制造新的路径含义。
        normalize_entry_name(&relative, limits)?;
        let directory = entry.name.directory;
        if !directory {
            total_bytes = total_bytes
                .checked_add(entry.size)
                .filter(|total| *total <= limits.max_total_bytes)
                .ok_or_else(too_large)?;
        }
        payload.push(PayloadEntry {
            index,
            relative,
            directory,
            size: entry.size,
        });
    }
    // 去前缀后可能产生新的重复或 file/dir 冲突（例如同名的目录 entry 和文件 entry）。
    let mut kinds: HashMap<&str, bool> = HashMap::with_capacity(payload.len());
    for entry in &payload {
        if kinds.insert(&entry.relative, entry.directory).is_some() {
            return Err(duplicate_error());
        }
    }
    let file_paths: HashSet<&str> = payload
        .iter()
        .filter(|entry| !entry.directory)
        .map(|entry| entry.relative.as_str())
        .collect();
    for entry in &payload {
        let mut cursor = entry.relative.as_str();
        while let Some((parent, _)) = cursor.rsplit_once('/') {
            if file_paths.contains(parent) {
                return Err(duplicate_error());
            }
            cursor = parent;
        }
    }
    let file_count = payload.iter().filter(|entry| !entry.directory).count() as u64;
    if file_count == 0 {
        return Err(archive_error(
            "VAULT_ARCHIVE_EMPTY",
            "Vault 压缩包内没有文件",
        ));
    }
    let has_quailcard = payload
        .iter()
        .any(|entry| is_quailcard_path(&entry.relative));
    Ok(Analysis {
        preview: ArchivePreview {
            entry_count: payload.len() as u64,
            file_count,
            total_bytes,
            has_quailcard,
            legacy_layout: manifest_index.is_none(),
        },
        payload,
    })
}

/// 写 staging：目录 create_dir_all、文件 create_new，逐字节流式校验实际大小。
fn extract_entries(
    archive: &mut ZipArchive<File>,
    staging_root: &Path,
    analysis: &Analysis,
    limits: &ArchiveLimits,
) -> Result<(), CommandError> {
    let staging = VaultState::new();
    staging.set_root(staging_root.to_path_buf())?;
    for entry in &analysis.payload {
        staging.safe_path(&entry.relative)?;
    }
    let mut total_written = 0u64;
    let mut buffer = vec![0u8; 64 * 1024];
    for entry in &analysis.payload {
        let target = staging.safe_path(&entry.relative)?;
        if entry.directory {
            fs::create_dir_all(&target).map_err(write_error)?;
            if !target.is_dir() {
                return Err(duplicate_error());
            }
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(write_error)?;
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(write_error)?;
        let mut zip_file = archive.by_index(entry.index).map_err(zip_read_error)?;
        if zip_file.size() != entry.size {
            return Err(corrupt_archive());
        }
        let mut limited = (&mut zip_file).take(entry.size.saturating_add(1));
        let mut counted = 0u64;
        loop {
            let read = limited.read(&mut buffer).map_err(read_io_error)?;
            if read == 0 {
                break;
            }
            counted = counted.saturating_add(read as u64);
            if counted > entry.size {
                return Err(corrupt_archive());
            }
            output.write_all(&buffer[..read]).map_err(write_error)?;
        }
        if counted != entry.size {
            return Err(corrupt_archive());
        }
        output.sync_all().map_err(write_error)?;
        total_written = total_written.saturating_add(counted);
        if total_written > limits.max_total_bytes {
            return Err(too_large());
        }
    }
    Ok(())
}

/// 路径最终非法（含二次 safe_path 失败）统一使用 VALIDATION_ERROR 更合适。
fn path_invalid() -> CommandError {
    super::entry::invalid_path()
}

/// manifest 校验失败（read_manifest 已有错误码时不再覆盖）。
fn manifest_invalid() -> CommandError {
    archive_error(
        "VAULT_ARCHIVE_MANIFEST_INVALID",
        "压缩包内的 Vault 清单无效",
    )
}

/// zip 解析/解压错误。
fn zip_read_error(error: zip::result::ZipError) -> CommandError {
    eprintln!("VAULT_ARCHIVE_READ_ERROR(detail): {error}");
    corrupt_archive()
}

/// 解压流本身的 IO/CRC 错误。
fn read_io_error(error: std::io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_READ_IO_ERROR(detail): {error}");
    corrupt_archive()
}

/// 归档损坏或不是 ZIP。
fn corrupt_archive() -> CommandError {
    archive_error("VAULT_ARCHIVE_INVALID", "压缩包已损坏或不是有效的 ZIP")
}

/// 不支持的条目类型/压缩/加密。
fn unsupported_error() -> CommandError {
    archive_error(
        "VAULT_ARCHIVE_UNSUPPORTED",
        "压缩包使用了暂不支持的格式、加密或符号链接",
    )
}

/// 重复或冲突条目。
fn duplicate_error() -> CommandError {
    archive_error(
        "VAULT_ARCHIVE_DUPLICATE_ENTRY",
        "压缩包内含重复或冲突的文件路径",
    )
}

/// 条目数超限。
fn too_many_entries() -> CommandError {
    archive_error("VAULT_ARCHIVE_TOO_MANY_ENTRIES", "压缩包内文件数量过多")
}

/// 单条目声明过大。
fn entry_too_large() -> CommandError {
    archive_error("VAULT_ARCHIVE_ENTRY_TOO_LARGE", "压缩包内单个文件过大")
}

/// 总解压大小超限。
fn too_large() -> CommandError {
    archive_error("VAULT_ARCHIVE_TOO_LARGE", "压缩包解压后的内容过大")
}

/// staging 目录创建失败。
fn staging_error(error: std::io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_STAGING_ERROR(detail): {error}");
    archive_error(
        "VAULT_ARCHIVE_STAGING_FAILED",
        "无法创建临时解压目录，请稍后重试",
    )
}

/// 写 staging 失败。
fn write_error(error: std::io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_WRITE_ERROR(detail): {error}");
    archive_error("VAULT_ARCHIVE_WRITE_FAILED", "解压 Vault 压缩包失败")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;
    use zip::{write::SimpleFileOptions, ZipWriter};

    /// 独立临时目录，Drop 时清理。
    struct Temp(PathBuf);

    impl Temp {
        /// 创建唯一临时目录。
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("qc-archive-import-{}", Uuid::now_v7()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        /// 清理测试目录。
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 用给定条目创建一个 zip 并返回路径。
    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        path.to_path_buf()
    }

    /// ZipWriter 拒绝写同名文件；用等长改名同时改 local/central header 制造真实重复条目。
    fn make_duplicate_zip(path: &Path) -> PathBuf {
        let zip = make_zip(path, &[("a.md", b"x"), ("b.md", b"y")]);
        let mut bytes = fs::read(&zip).unwrap();
        let needle = b"b.md";
        let replacement = b"a.md";
        let positions: Vec<usize> = bytes
            .windows(needle.len())
            .enumerate()
            .filter(|(_, window)| *window == needle)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(positions.len(), 2, "local 与 central header 各有一处文件名");
        for index in positions {
            bytes[index..index + needle.len()].copy_from_slice(replacement);
        }
        fs::write(&zip, bytes).unwrap();
        zip
    }

    /// 默认限额的预览结果。
    fn preview(files: &[(&str, &[u8])]) -> Result<ArchivePreview, CommandError> {
        let temp = Temp::new();
        let zip = make_zip(&temp.0.join("in.zip"), files);
        inspect_archive(&zip, &ArchiveLimits::default())
    }

    #[test]
    /// 根级内容与单一顶层目录 zip 都能识别；无 .quailcard 时仅标记而不拒绝。
    fn accepts_legacy_root_and_single_top_zip() {
        let root = preview(&[("a.md", b"# a"), (".quailcard/config.json", b"{}")]).unwrap();
        assert!(root.legacy_layout);
        assert!(root.has_quailcard);
        assert_eq!(root.file_count, 2);
        let wrapped = preview(&[
            ("Vault/a.md", b"# a"),
            ("Vault/.quailcard/config.json", b"{}"),
        ])
        .unwrap();
        assert!(wrapped.legacy_layout);
        assert!(wrapped.has_quailcard);
        let no_card = preview(&[("a.md", b"# a")]).unwrap();
        assert!(!no_card.has_quailcard);
    }

    #[test]
    /// 规范 manifest + vault/ 布局可解析；高版本 manifest 熔断。
    fn accepts_manifest_and_fuses_newer_version() {
        let manifest =
            r#"{"formatVersion":1,"kind":"quailcard-vault-archive","payloadRoot":"vault"}"#;
        let ok = preview(&[
            ("quailcard-vault-manifest.json", manifest.as_bytes()),
            ("vault/a.md", b"# a"),
        ])
        .unwrap();
        assert!(!ok.legacy_layout);
        assert_eq!(ok.file_count, 1);
        let newer = manifest.replace("\"formatVersion\":1", "\"formatVersion\":99");
        let error = preview(&[
            ("quailcard-vault-manifest.json", newer.as_bytes()),
            ("vault/a.md", b"# a"),
        ])
        .unwrap_err();
        assert_eq!(error.code, "VAULT_ARCHIVE_FORMAT_NEWER");
    }

    #[test]
    /// zip slip 名字、重复和文件/目录冲突必须在打开前拒绝。
    fn rejects_zip_slip_and_duplicates() {
        assert_eq!(
            preview(&[("../evil.md", b"x")]).unwrap_err().code,
            "VAULT_ARCHIVE_PATH_INVALID"
        );
        let temp = Temp::new();
        let duplicate = make_duplicate_zip(&temp.0.join("dup.zip"));
        assert_eq!(
            inspect_archive(&duplicate, &ArchiveLimits::default())
                .unwrap_err()
                .code,
            "VAULT_ARCHIVE_DUPLICATE_ENTRY"
        );
        assert_eq!(
            preview(&[("a", b"x"), ("a/b.md", b"y")]).unwrap_err().code,
            "VAULT_ARCHIVE_DUPLICATE_ENTRY"
        );
    }

    #[test]
    /// 符号链接 entry 整包拒绝且不会在 staging 外写文件。
    fn rejects_symlink_entries() {
        let temp = Temp::new();
        let zip_path = temp.0.join("sym.zip");
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .add_symlink("../outside", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
        let error = inspect_archive(&zip_path, &ArchiveLimits::default()).unwrap_err();
        assert_eq!(error.code, "VAULT_ARCHIVE_SYMLINK");
        let staging = temp.0.join("staging");
        let error = extract_archive(
            &zip_path,
            &staging,
            &ArchiveLimits::default(),
            u64::MAX,
            fs::metadata(&zip_path).unwrap().len(),
        )
        .unwrap_err();
        assert_eq!(error.code, "VAULT_ARCHIVE_SYMLINK");
        assert!(!staging.exists());
    }

    #[test]
    /// 声明大小超过限额在写盘前拒绝（bomb 防线）。
    fn rejects_declared_size_over_limit() {
        let limits = ArchiveLimits {
            max_entry_bytes: 3,
            ..Default::default()
        };
        let temp = Temp::new();
        let zip = make_zip(&temp.0.join("big.zip"), &[("a.md", b"hello")]);
        assert_eq!(
            inspect_archive(&zip, &limits).unwrap_err().code,
            "VAULT_ARCHIVE_ENTRY_TOO_LARGE"
        );
        let limits = ArchiveLimits {
            max_total_bytes: 3,
            ..Default::default()
        };
        assert_eq!(
            inspect_archive(&zip, &limits).unwrap_err().code,
            "VAULT_ARCHIVE_TOO_LARGE"
        );
    }

    #[test]
    /// 正常解压到 staging 并按布局还原内容；空间不足时不动 staging。
    fn extracts_and_checks_space() {
        let temp = Temp::new();
        let manifest =
            r#"{"formatVersion":1,"kind":"quailcard-vault-archive","payloadRoot":"vault"}"#;
        let zip = make_zip(
            &temp.0.join("ok.zip"),
            &[
                ("quailcard-vault-manifest.json", manifest.as_bytes()),
                ("vault/笔记.md", "# hi".as_bytes()),
                ("vault/.quailcard/config.json", b"{}"),
            ],
        );
        let archive_bytes = fs::metadata(&zip).unwrap().len();
        let staging = temp.0.join("staging");
        let too_little =
            extract_archive(&zip, &staging, &ArchiveLimits::default(), 1, archive_bytes)
                .unwrap_err();
        assert_eq!(too_little.code, "VAULT_ARCHIVE_NO_SPACE");
        assert!(!staging.exists());

        let preview = extract_archive(
            &zip,
            &staging,
            &ArchiveLimits::default(),
            u64::MAX,
            archive_bytes,
        )
        .unwrap();
        assert!(preview.has_quailcard);
        assert_eq!(fs::read(staging.join("笔记.md")).unwrap(), b"# hi");
        assert_eq!(
            fs::read(staging.join(".quailcard/config.json")).unwrap(),
            b"{}"
        );
    }

    #[test]
    /// 恶意 zip 校验失败时不创建 staging、不写父目录，也不动已有 Vault 数据。
    fn failed_extract_leaves_existing_vault_untouched() {
        let temp = Temp::new();
        let vault = temp.0.join("vault");
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("旧笔记.md"), "old").unwrap();
        let zip = make_zip(&temp.0.join("evil.zip"), &[("../evil.md", b"x")]);
        let staging = temp.0.join("vault.import-test");
        let error = extract_archive(
            &zip,
            &staging,
            &ArchiveLimits::default(),
            u64::MAX,
            fs::metadata(&zip).unwrap().len(),
        )
        .unwrap_err();
        assert_eq!(error.code, "VAULT_ARCHIVE_PATH_INVALID");
        assert!(!staging.exists());
        assert!(!temp.0.join("evil.md").exists());
        assert_eq!(fs::read(vault.join("旧笔记.md")).unwrap(), b"old");
    }
}
