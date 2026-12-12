use super::{sanitize_agent_document, sanitize_relative, VaultState};
use crate::error::CommandError;
use std::path::{Component, PathBuf};

impl VaultState {
    /// 检查每个已存在祖先及目标，拒绝链接穿越与 Windows 路径别名。
    pub(crate) fn safe_path(&self, relative: &str) -> Result<PathBuf, CommandError> {
        let relative = sanitize_relative(relative)?;
        let root = self
            .root()?
            .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先选择知识库"))?;
        let mut target = root.clone();
        for component in relative.components() {
            if let Component::Normal(name) = component {
                let name = name.to_string_lossy();
                let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
                if name.ends_with(['.', ' '])
                    || name.contains(':')
                    || [
                        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
                        "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
                        "LPT7", "LPT8", "LPT9",
                    ]
                    .contains(&stem.as_str())
                {
                    return Err(CommandError::validation("文件路径包含不支持的名称"));
                }
                target.push(name.as_ref());
                if let Ok(metadata) = std::fs::symlink_metadata(&target) {
                    if metadata.file_type().is_symlink()
                        || !target.canonicalize()?.starts_with(&root)
                    {
                        return Err(CommandError::validation("不允许通过链接访问文件"));
                    }
                }
            }
        }
        Ok(target)
    }

    /// 全库搜索只枚举候选路径，正文在命中范围和安全检查后按需读取。
    pub(crate) fn agent_document_paths(&self) -> Result<Vec<String>, CommandError> {
        let root = self
            .root()?
            .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先选择知识库"))?;
        let mut pending = vec![(root, String::new())];
        let mut paths = Vec::new();
        while let Some((directory, prefix)) = pending.pop() {
            for entry in std::fs::read_dir(directory)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') || name.contains('\\') {
                    continue;
                }
                let relative = format!("{prefix}{name}");
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    if let Ok(path) = self.safe_path(&relative) {
                        if path == entry.path() && path.canonicalize()? == path {
                            pending.push((path, format!("{relative}/")));
                        }
                    }
                } else if kind.is_file() && sanitize_agent_document(&relative).is_ok() {
                    paths.push(relative);
                }
            }
        }
        Ok(paths)
    }

    /// Agent 只访问 Markdown、单词组与独立卡组，排除内部目录和隐藏目录。
    pub(crate) fn agent_document_path(&self, relative: &str) -> Result<PathBuf, CommandError> {
        let path = self.safe_path(&sanitize_agent_document(relative)?)?;
        // Windows 目录联接和短文件名可能指向库内隐藏目录，单纯检查根前缀不足。
        #[cfg(windows)]
        if path.try_exists()? && path.canonicalize()? != path {
            return Err(CommandError::validation("不允许通过路径别名访问资料"));
        }
        Ok(path)
    }
}
