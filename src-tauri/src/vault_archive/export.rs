//! Vault 导出：遍历整个 Vault 根（含隐藏目录与空目录）并写成 manifest + vault/ 的 zip。

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use zip::{
    write::{SimpleFileOptions, ZipWriter},
    CompressionMethod,
};

use super::{
    archive_error,
    entry::{is_export_temporary, is_quailcard_path, normalize_entry_name, ArchiveLimits},
    manifest::{VaultArchiveManifest, MANIFEST_FILE_NAME, PAYLOAD_ROOT},
};
use crate::error::CommandError;

/// 一个待导出的普通文件。
#[derive(Debug, Clone)]
pub(crate) struct ExportFile {
    pub relative: String,
    pub absolute: PathBuf,
    pub size: u64,
}

/// 导出计划：dirs 包含空字符串根，files 按相对路径排序。
#[derive(Debug, Clone, Default)]
pub(crate) struct ExportPlan {
    pub dirs: Vec<String>,
    pub files: Vec<ExportFile>,
    pub skipped_symlinks: usize,
}

/// 导出的统计，与 manifest 和导出结果共用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExportSummary {
    pub entry_count: u64,
    pub file_count: u64,
    pub total_bytes: u64,
    pub includes_quailcard: bool,
    pub skipped_symlinks: usize,
}

/// 全树遍历 Vault 根；不跟随符号链接，不把对象存储/链接当用户数据。
pub(crate) fn build_export_plan(root: &Path) -> Result<ExportPlan, CommandError> {
    let mut plan = ExportPlan {
        dirs: vec![String::new()],
        ..Default::default()
    };
    walk_export(root, root, &mut plan)?;
    plan.dirs.sort();
    plan.files
        .sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(plan)
}

/// 递归遍历一个目录；relative 为当前目录相对 Vault 根的路径（根为空）。
fn walk_export(root: &Path, directory: &Path, plan: &mut ExportPlan) -> Result<(), CommandError> {
    let entries = fs::read_dir(directory).map_err(export_io_error)?;
    for entry in entries {
        let entry = entry.map_err(export_io_error)?;
        let name = entry.file_name().into_string().map_err(|_| {
            archive_error(
                "VAULT_ARCHIVE_PATH_INVALID",
                "Vault 内有无法用 UTF-8 表示的文件名",
            )
        })?;
        let relative = directory
            .strip_prefix(root)
            .ok()
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| format!("{}/{}", path.to_string_lossy().replace('\\', "/"), name))
            .unwrap_or_else(|| name.clone());
        let file_type = entry.file_type().map_err(export_io_error)?;
        if file_type.is_symlink() {
            // 符号链接可能指向 Vault 外，导出时只能跳过并计数，不能 resolve。
            plan.skipped_symlinks += 1;
            continue;
        }
        if file_type.is_dir() {
            validate_export_relative(&relative)?;
            plan.dirs.push(relative);
            walk_export(root, &entry.path(), plan)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if is_export_temporary(&relative) {
            continue;
        }
        validate_export_relative(&relative)?;
        let metadata = entry.metadata().map_err(export_io_error)?;
        plan.files.push(ExportFile {
            relative,
            absolute: entry.path(),
            size: metadata.len(),
        });
    }
    Ok(())
}

/// 导出前用导入端同一规则检查路径，保证自己产出的 zip 一定能被自己的导入器接受。
fn validate_export_relative(relative: &str) -> Result<(), CommandError> {
    normalize_entry_name(relative, &ArchiveLimits::default()).map(|_| ())
}

/// 根据计划计算导出统计并生成 manifest。
pub(crate) fn summarize_plan(plan: &ExportPlan) -> Result<ExportSummary, CommandError> {
    let total_bytes = plan
        .files
        .iter()
        .try_fold(0u64, |total, file| total.checked_add(file.size))
        .ok_or_else(|| archive_error("VAULT_ARCHIVE_TOO_LARGE", "Vault 内容过大，无法导出"))?;
    let includes_quailcard = plan
        .dirs
        .iter()
        .chain(plan.files.iter().map(|file| &file.relative))
        .any(|relative| is_quailcard_path(relative));
    Ok(ExportSummary {
        entry_count: (plan.dirs.len() as u64).saturating_add(plan.files.len() as u64),
        file_count: plan.files.len() as u64,
        total_bytes,
        includes_quailcard,
        skipped_symlinks: plan.skipped_symlinks,
    })
}

/// 写出规范 zip：manifest 在根，随后 vault/ 目录 entry 与全部文件。
pub(crate) fn write_export_zip(
    destination: &Path,
    plan: &ExportPlan,
) -> Result<ExportSummary, CommandError> {
    let summary = summarize_plan(plan)?;
    let manifest = VaultArchiveManifest::for_export(
        summary.entry_count,
        summary.file_count,
        summary.total_bytes,
        summary.includes_quailcard,
    );
    let manifest_bytes = manifest.to_json()?;
    let file = File::create(destination).map_err(export_io_error)?;
    let mut zip = ZipWriter::new(file).set_auto_large_file();
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(MANIFEST_FILE_NAME, options)
        .map_err(zip_error)?;
    zip.write_all(&manifest_bytes).map_err(export_io_error)?;
    for directory in &plan.dirs {
        let name = if directory.is_empty() {
            format!("{PAYLOAD_ROOT}/")
        } else {
            format!("{PAYLOAD_ROOT}/{directory}/")
        };
        zip.add_directory(name, options).map_err(zip_error)?;
    }
    for file in &plan.files {
        let mut input = File::open(&file.absolute).map_err(export_io_error)?;
        zip.start_file(format!("{PAYLOAD_ROOT}/{}", file.relative), options)
            .map_err(zip_error)?;
        let written = io::copy(&mut input, &mut zip).map_err(export_io_error)?;
        if written != file.size {
            // 文件在遍历与写入之间变化时不能产出缺内容的备份。
            return Err(archive_error(
                "VAULT_ARCHIVE_CHANGED",
                "导出时 Vault 内容发生变化，请重试",
            ));
        }
    }
    let file = zip.finish().map_err(zip_error)?;
    file.sync_all().map_err(export_io_error)?;
    Ok(summary)
}

/// zip crate 错误统一转为安全文案，细节只记日志。
fn zip_error(error: zip::result::ZipError) -> CommandError {
    eprintln!("VAULT_ARCHIVE_EXPORT_ZIP_ERROR(detail): {error}");
    archive_error("VAULT_ARCHIVE_EXPORT_FAILED", "导出 Vault 压缩包失败")
}

/// 文件系统错误统一转为安全文案，细节只记日志。
fn export_io_error(error: io::Error) -> CommandError {
    eprintln!("VAULT_ARCHIVE_EXPORT_IO_ERROR(detail): {error}");
    archive_error(
        "VAULT_ARCHIVE_EXPORT_FAILED",
        "读取 Vault 内容失败，无法导出",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// 独立临时目录，Drop 时清理。
    struct Temp(PathBuf);

    impl Temp {
        /// 创建唯一临时目录。
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("qc-archive-export-{}", Uuid::now_v7()));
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

    /// 写入多个文件并自动建父目录。
    fn put(root: &Path, relative: &str, content: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    /// 计划包含 .quailcard 全部分支与空目录，排除四类临时文件，不跟随 symlink。
    fn plan_includes_hidden_and_skips_temporaries() {
        let temp = Temp::new();
        let root = temp.0.join("vault");
        fs::create_dir_all(&root).unwrap();
        put(&root, "笔记.md", "# hi");
        put(&root, ".quailcard/decks/x.json", "{}");
        put(&root, ".quailcard/.detached/a.json", "{}");
        put(&root, ".quailcard/agent/.recycle/a.md", "recycle");
        put(&root, ".quailcard/agent/.video/.qc-1.wav", "temp");
        put(&root, ".quailcard/a.json.0190.tmp", "temp");
        put(&root, "attachments/p.png", "png");
        fs::create_dir_all(root.join("empty")).unwrap();
        let plan = build_export_plan(&root).unwrap();
        let files: Vec<&str> = plan
            .files
            .iter()
            .map(|file| file.relative.as_str())
            .collect();
        assert!(files.contains(&"笔记.md"));
        assert!(files.contains(&".quailcard/.detached/a.json"));
        assert!(files.contains(&".quailcard/agent/.recycle/a.md"));
        assert!(files.contains(&"attachments/p.png"));
        assert!(!files.iter().any(|file| file.ends_with(".tmp")));
        assert!(!files.iter().any(|file| file.contains(".qc-")));
        assert!(plan.dirs.contains(&"empty".to_string()));
        assert!(summarize_plan(&plan).unwrap().includes_quailcard);
    }

    #[test]
    /// 导出的规范 zip 可被自己的导入器重新识别并完整还原（含嵌套 .quailcard 与空目录）。
    fn export_import_roundtrip() {
        let temp = Temp::new();
        let root = temp.0.join("vault");
        fs::create_dir_all(&root).unwrap();
        put(&root, "笔记/a.md", "# 标题");
        put(
            &root,
            ".quailcard/wordgroups/a.json",
            "{\"formatVersion\":1}",
        );
        put(&root, ".quailcard/.detached/a.json", "{}");
        put(&root, ".quailcard/agent/.recycle/a.md", "recycle");
        put(&root, "attachments/a.png", "png");
        fs::create_dir_all(root.join("empty")).unwrap();
        let plan = build_export_plan(&root).unwrap();
        let zip_path = temp.0.join("export.zip");
        let summary = write_export_zip(&zip_path, &plan).unwrap();
        assert!(summary.includes_quailcard);
        assert_eq!(summary.file_count, 5);
        let preview =
            crate::vault_archive::import::inspect_archive(&zip_path, &ArchiveLimits::default())
                .unwrap();
        assert!(!preview.legacy_layout);
        assert!(preview.has_quailcard);
        assert_eq!(preview.file_count, summary.file_count);
        let staging = temp.0.join("staging");
        crate::vault_archive::import::extract_archive(
            &zip_path,
            &staging,
            &ArchiveLimits::default(),
            u64::MAX,
            fs::metadata(&zip_path).unwrap().len(),
        )
        .unwrap();
        assert_eq!(
            fs::read(staging.join("笔记/a.md")).unwrap(),
            "# 标题".as_bytes()
        );
        assert_eq!(
            fs::read(staging.join(".quailcard/.detached/a.json")).unwrap(),
            b"{}"
        );
        assert_eq!(
            fs::read(staging.join(".quailcard/agent/.recycle/a.md")).unwrap(),
            b"recycle"
        );
        assert!(staging.join("empty").is_dir());
        assert!(!staging.join(".quailcard/agent/.video/.qc-1.wav").exists());
    }
}
