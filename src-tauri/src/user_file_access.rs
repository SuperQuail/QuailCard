//! 用户通过系统文件对话框选中的 FilePath 访问层。
//!
//! Android 的 dialog 返回 content:// URL，不能用 FilePath::into_path 或 std::fs
//! 直接打开；这里统一走 tauri-plugin-fs 的 FsExt::fs().open（Android 端经
//! ContentResolver 拿 fd）。Rust 侧不经过前端 capability 校验，因此无需新增
//! fs 权限；但 provider 失效时插件可能 panic，必须在阻塞任务中并在这里兜住。

use std::{
    fs::File,
    io::{self, Read, Write},
};

use tauri::{AppHandle, Manager};
use tauri_plugin_fs::{FilePath, FsExt, OpenOptions as FsOpenOptions};

use crate::error::CommandError;

/// 只读打开用户选中的文件；content URI 与普通路径走同一个入口。
pub(crate) fn open_for_read(app: &AppHandle, file: &FilePath) -> io::Result<File> {
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut options = FsOpenOptions::new();
        options.read(true);
        app.fs().open(file.clone(), options)
    }));
    match opened {
        Ok(result) => result,
        Err(_) => Err(io::Error::other("selected file provider panicked")),
    }
}

/// 写打开用户选中的保存目标；对 content URI 映射为 Android mode "wt"。
pub(crate) fn open_for_write(app: &AppHandle, file: &FilePath) -> io::Result<File> {
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut options = FsOpenOptions::new();
        options.write(true).create(true).truncate(true);
        app.fs().open(file.clone(), options)
    }));
    match opened {
        Ok(result) => result,
        Err(_) => Err(io::Error::other("selected file provider panicked")),
    }
}

/// 取选中文件的显示名：普通路径用 file_name，content URI 用 Tauri Android 的
/// PathResolver::file_name（内部调用 ContentResolver 查 DISPLAY_NAME）。
pub(crate) fn selected_file_name(app: &AppHandle, file: &FilePath) -> String {
    match file {
        FilePath::Path(path) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        FilePath::Url(url) if url.scheme() == "file" => url
            .to_file_path()
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default(),
        FilePath::Url(url) => app.path().file_name(url.as_str()).unwrap_or_default(),
    }
}

/// 读一个有上限的文件（content URI 的 metadata 不可靠，只能实际计数）。
pub(crate) fn read_file_limited(
    app: &AppHandle,
    file: &FilePath,
    limit: u64,
    too_large_message: &'static str,
) -> Result<Vec<u8>, CommandError> {
    let reader = open_for_read(app, file).map_err(read_error)?;
    let mut bytes = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() as u64 > limit {
        return Err(CommandError::validation(too_large_message));
    }
    Ok(bytes)
}

/// 把字节写到用户选中的保存目标（content URI 直接写 fd；本地路径可另行原子写）。
pub(crate) fn write_bytes(
    app: &AppHandle,
    file: &FilePath,
    bytes: &[u8],
) -> Result<u64, CommandError> {
    let mut writer = open_for_write(app, file).map_err(write_error)?;
    writer.write_all(bytes).map_err(write_error)?;
    writer.sync_all().map_err(write_error)?;
    Ok(bytes.len() as u64)
}

/// 把任意 reader 流式写到用户选中的目标，返回写入字节数。
pub(crate) fn write_from_reader<R: Read>(
    app: &AppHandle,
    file: &FilePath,
    reader: &mut R,
) -> Result<u64, CommandError> {
    let mut writer = open_for_write(app, file).map_err(write_error)?;
    let written = io::copy(reader, &mut writer).map_err(write_error)?;
    writer.sync_all().map_err(write_error)?;
    Ok(written)
}

/// 读取用户选中文件失败的安全错误。
fn read_error(error: io::Error) -> CommandError {
    eprintln!("USER_FILE_READ_ERROR(detail): {error}");
    CommandError::new("USER_FILE_READ_ERROR", "无法读取所选文件")
}

/// 写入用户选中目标失败的安全错误（沿用附件另存既有的 SAVE_ERROR）。
fn write_error(error: io::Error) -> CommandError {
    eprintln!("USER_FILE_WRITE_ERROR(detail): {error}");
    CommandError::new("SAVE_ERROR", "保存文件失败")
}
