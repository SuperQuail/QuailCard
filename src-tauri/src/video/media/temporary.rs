//! 导出任务的同目录临时路径守卫。

use std::path::{Path, PathBuf};

/// 同目录随机临时文件；成功提交由调用方 rename，其他情况由 Drop 清理。
pub(super) struct Temporary(pub(super) PathBuf);

impl Temporary {
    /// 在输出文件同目录生成带真实扩展名的随机临时路径，保证同卷原子替换。
    pub(super) fn beside(output: &Path, extension: &str) -> Self {
        Self(output.with_file_name(format!(".qc-{}.{}", uuid::Uuid::now_v7(), extension)))
    }
}

impl Drop for Temporary {
    /// 错误、取消和 future 被丢弃时清理本次临时文件，不触碰已有目标。
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
