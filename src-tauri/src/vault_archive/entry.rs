//! 归档条目名、布局识别与导出临时文件判定；均为不触碰文件系统的纯规则。

use crate::error::CommandError;

use super::archive_error;

/// 路径与大小限额。默认值面向手机导入，测试可构造更小的值验证边界。
#[derive(Debug, Clone)]
pub(crate) struct ArchiveLimits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
    pub max_archive_bytes: u64,
    pub max_path_bytes: usize,
    pub max_segment_bytes: usize,
    pub max_depth: usize,
}

impl Default for ArchiveLimits {
    /// 绝对上限只用于防 zip bomb；真正可用空间还要看设备剩余空间。
    fn default() -> Self {
        Self {
            max_entries: 50_000,
            max_entry_bytes: 2 * 1024 * 1024 * 1024,
            max_total_bytes: 8 * 1024 * 1024 * 1024,
            max_archive_bytes: 8 * 1024 * 1024 * 1024,
            max_path_bytes: 4096,
            max_segment_bytes: 255,
            max_depth: 64,
        }
    }
}

/// 校验后的归档内路径（不含 vault/ 等布局前缀）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchiveEntryName {
    pub path: String,
    pub directory: bool,
}

/// zip 内条目名净化。
///
/// 与 vaultfs::sanitize_relative 相同地拒绝反斜杠、绝对路径、父目录与盘符，
/// 另外必须在 trim 前就拒绝首尾空白、空段、句点段、冒号和超长名——因为
/// Path::components() 会自动折叠 a//b 和 ./a，不能拿来判断 zip 名字是否合法。
pub(crate) fn normalize_entry_name(
    raw: &str,
    limits: &ArchiveLimits,
) -> Result<ArchiveEntryName, CommandError> {
    let directory = raw.ends_with('/');
    let body = if directory {
        &raw[..raw.len() - 1]
    } else {
        raw
    };
    if body.is_empty()
        || body.len() > limits.max_path_bytes
        || body != body.trim()
        || body.starts_with('/')
        || body.contains('\\')
        || body.contains(':')
        || body.chars().any(char::is_control)
    {
        return Err(invalid_path());
    }
    let segments: Vec<&str> = body.split('/').collect();
    if segments.len() > limits.max_depth
        || segments.iter().any(|segment| {
            segment.is_empty()
                || *segment == "."
                || *segment == ".."
                || segment.len() > limits.max_segment_bytes
        })
    {
        return Err(invalid_path());
    }
    Ok(ArchiveEntryName {
        path: body.to_string(),
        directory,
    })
}

/// 归档布局：规范 manifest+vault、旧式内容在根、旧式单一顶层目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArchiveLayout {
    Manifest,
    Root,
    SingleTop(String),
}

/// 根据已校验条目与是否发现 manifest 判断布局。
///
/// 只有所有条目都位于同一个顶层目录下时才剥掉该顶层目录；若根级还有
/// 文件或空目录则不剥，避免凭空丢掉用户内容。目录条目本身不决定共有前缀。
pub(crate) fn detect_layout(entries: &[ArchiveEntryName], manifest_present: bool) -> ArchiveLayout {
    if manifest_present {
        return ArchiveLayout::Manifest;
    }
    let mut common: Option<&str> = None;
    let mut all_nested = true;
    for entry in entries.iter().filter(|entry| !entry.directory) {
        let Some((head, _)) = entry.path.split_once('/') else {
            all_nested = false;
            break;
        };
        match common {
            None => common = Some(head),
            Some(existing) if existing == head => {}
            Some(_) => {
                all_nested = false;
                break;
            }
        }
    }
    let Some(top) = common.filter(|_| all_nested) else {
        return ArchiveLayout::Root;
    };
    let all_under_top = entries.iter().all(|entry| {
        entry.path == top
            || entry
                .path
                .strip_prefix(top)
                .is_some_and(|rest| rest.starts_with('/'))
    });
    if all_under_top {
        ArchiveLayout::SingleTop(top.to_string())
    } else {
        ArchiveLayout::Root
    }
}

/// 去掉布局前缀，得到相对 Vault 根的路径。返回 None 表示布局根目录本身，跳过。
pub(crate) fn payload_relative_path(
    layout: &ArchiveLayout,
    entry: &ArchiveEntryName,
) -> Result<Option<String>, CommandError> {
    let stripped = match layout {
        ArchiveLayout::Manifest => {
            if entry.directory && entry.path == super::manifest::PAYLOAD_ROOT {
                return Ok(None);
            }
            entry
                .path
                .strip_prefix(&format!("{}/", super::manifest::PAYLOAD_ROOT))
                .map(str::to_string)
        }
        ArchiveLayout::SingleTop(top) => {
            if entry.directory && entry.path == *top {
                return Ok(None);
            }
            entry
                .path
                .strip_prefix(&format!("{top}/"))
                .map(str::to_string)
        }
        ArchiveLayout::Root => Some(entry.path.clone()),
    };
    stripped.map(Some).ok_or_else(layout_invalid)
}

/// 判断路径是否位于 .quailcard/（用户数据目录）；只对已经去掉布局前缀的路径调用。
pub(crate) fn is_quailcard_path(relative: &str) -> bool {
    relative == ".quailcard" || relative.starts_with(".quailcard/")
}

/// 导出时跳过应用自身崩溃残留的临时文件；导入时绝不能拿这个当白名单。
pub(crate) fn is_export_temporary(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    name.ends_with(".tmp")
        || name.starts_with(".quailcard-save-")
        || name.starts_with(".qc-")
        || (name.starts_with(".quail-video-") && name.ends_with(".part"))
}

/// 归档路径非法时的统一错误。
pub(crate) fn invalid_path() -> CommandError {
    archive_error("VAULT_ARCHIVE_PATH_INVALID", "压缩包内含不安全的文件路径")
}

/// 布局与 manifest/payload 不一致时的统一错误。
pub(crate) fn layout_invalid() -> CommandError {
    archive_error(
        "VAULT_ARCHIVE_LAYOUT_INVALID",
        "压缩包的 Vault 目录布局无效",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 默认限额下的路径验证结果，供多组用例共享。
    fn name(value: &str) -> Result<ArchiveEntryName, CommandError> {
        normalize_entry_name(value, &ArchiveLimits::default())
    }

    #[test]
    /// 拒绝 zip slip 的全部形态：父目录、绝对路径、盘符、反斜杠、空段和句点段。
    fn rejects_zip_slip_shapes() {
        for raw in [
            "../x.md",
            "a/../../b.md",
            "/etc/passwd",
            "C:/x.md",
            "C:\\x.md",
            "a\\b.md",
            "a//b.md",
            "a/./b.md",
            "a/\0b.md",
            "a\nb.md",
            "a:b.md",
            " a.md",
            "a.md ",
            "",
            "/",
        ] {
            assert!(name(raw).is_err(), "应拒绝 {raw:?}");
        }
    }

    #[test]
    /// 正常的中文、隐藏路径、目录尾斜杠都保留；目录由尾部斜杠标识。
    fn accepts_normal_paths() {
        let entry = name("笔记/子目录/.隐藏.md").unwrap();
        assert_eq!(entry.path, "笔记/子目录/.隐藏.md");
        assert!(!entry.directory);
        let dir = name(".quailcard/.detached/").unwrap();
        assert_eq!(dir.path, ".quailcard/.detached");
        assert!(dir.directory);
    }

    #[test]
    /// 布局：manifest 优先；无 manifest 时共享单一顶层目录才剥离，根级文件则不剥。
    fn detects_layouts() {
        let entries = vec![
            ArchiveEntryName {
                path: "Vault".into(),
                directory: true,
            },
            ArchiveEntryName {
                path: "Vault/a.md".into(),
                directory: false,
            },
            ArchiveEntryName {
                path: "Vault/.quailcard/config.json".into(),
                directory: false,
            },
        ];
        assert_eq!(
            detect_layout(&entries, false),
            ArchiveLayout::SingleTop("Vault".into())
        );
        assert_eq!(detect_layout(&entries, true), ArchiveLayout::Manifest);
        let root_entries = vec![
            ArchiveEntryName {
                path: "a.md".into(),
                directory: false,
            },
            ArchiveEntryName {
                path: "dir/b.md".into(),
                directory: false,
            },
        ];
        assert_eq!(detect_layout(&root_entries, false), ArchiveLayout::Root);
        let untouched = vec![
            ArchiveEntryName {
                path: "Vault/a.md".into(),
                directory: false,
            },
            ArchiveEntryName {
                path: "Other".into(),
                directory: true,
            },
        ];
        assert_eq!(detect_layout(&untouched, false), ArchiveLayout::Root);
    }

    #[test]
    /// 导出的临时文件判定覆盖项目内全部已知临时命名，不误伤 .detached 与 .bak。
    fn recognizes_only_app_temporary_names() {
        for path in [
            ".quailcard/a.json.0190abcd.tmp",
            ".quailcard/config.0190.tmp",
            "attachments/.quailcard-save-0190",
            ".quailcard/agent/.video/tasks/x/.qc-0190.wav",
            ".quailcard/agent/.video/x/.quail-video-0190.part",
        ] {
            assert!(is_export_temporary(path), "应排除 {path}");
        }
        for path in [
            ".quailcard/.detached/a.json",
            ".quailcard/agent/.recycle/a.md",
            ".quailcard/config.0190.bak",
            "notes/.DS_Store",
        ] {
            assert!(!is_export_temporary(path), "不应排除 {path}");
        }
    }

    #[test]
    /// 较小限额会在名字/段长度和层数处拒绝。
    fn enforces_path_limits() {
        let limits = ArchiveLimits {
            max_path_bytes: 10,
            max_segment_bytes: 4,
            max_depth: 2,
            ..Default::default()
        };
        assert!(normalize_entry_name("abcde.md", &limits).is_err());
        assert!(normalize_entry_name("a/b/c.md", &limits).is_err());
        assert!(normalize_entry_name("abcd", &limits).is_ok());
    }
}
