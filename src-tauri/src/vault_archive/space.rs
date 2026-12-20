//! 导入前剩余空间检查：Android/unix 用 statvfs，其他平台在测试/桌面不阻断。

use std::path::Path;

use super::archive_error;
use crate::error::CommandError;

/// 读取目标路径所在文件系统的可用字节数；非 unix 平台返回极大值（Android 才强制检查）。
pub(crate) fn available_bytes(path: &Path) -> std::io::Result<u64> {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let raw = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| std::io::Error::other("path contains NUL"))?;
        let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // 安全：statvfs 只写传入的 stats，路径 CString 在调用期间保持存活。
        let status = unsafe { libc::statvfs(raw.as_ptr(), stats.as_mut_ptr()) };
        if status != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let stats = unsafe { stats.assume_init() };
        // statvfs 的块计数字段宽度随平台变化（macOS/iOS 为 32 位，Linux/Android 为 64 位）。
        // 用 Into 的提升代替 as：既适配所有平台，也不会触发 Android clippy 的 unnecessary_cast。
        fn blocks_to_u64<T: Into<u64>>(value: T) -> u64 {
            value.into()
        }
        Ok(blocks_to_u64(stats.f_bavail).saturating_mul(blocks_to_u64(stats.f_frsize)))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(u64::MAX)
    }
}

/// 解压所需空间的保守估算：压缩包缓存 + 解压总量 + 5% 余量（至少 64 MiB）。
pub(crate) fn required_bytes(archive_bytes: u64, total_uncompressed: u64) -> u64 {
    archive_bytes
        .saturating_add(total_uncompressed)
        .saturating_add(std::cmp::max(64 * 1024 * 1024, total_uncompressed / 20))
}

/// 可用空间不足时返回安全错误，不开始写入 staging。
pub(crate) fn ensure_space(required: u64, available: u64) -> Result<(), CommandError> {
    if available < required {
        return Err(archive_error(
            "VAULT_ARCHIVE_NO_SPACE",
            "设备存储空间不足，无法导入这个 Vault 压缩包",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 空间预算包含压缩包、解压总量与最少 64 MiB 余量，并避免加法溢出。
    fn budget_has_margin_and_saturates() {
        let required = required_bytes(100, 1000);
        assert_eq!(required, 100 + 1000 + 64 * 1024 * 1024);
        assert_eq!(required_bytes(u64::MAX, 1), u64::MAX);
    }

    #[test]
    /// 不足时不放行，恰好相等时放行。
    fn rejects_insufficient_space() {
        assert_eq!(
            ensure_space(10, 9).unwrap_err().code,
            "VAULT_ARCHIVE_NO_SPACE"
        );
        assert!(ensure_space(10, 10).is_ok());
    }
}
