//! Android 专用：注册并调用后台复制词典资产的 Kotlin 插件。
//!
//! Tauri 的 FsExt 在 Android 会把插件命令投递到 wry 主线程；851MB 的
//! asset 复制若走 FsPlugin 会冻结 UI。本模块的 Kotlin 命令只做参数解析
//! 与启动工作线程，实际 AssetManager 读取和文件写入不在主线程执行。

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    Manager, Wry,
};

use crate::{
    dictionary::open_connection,
    dictionary_staging::{
        commit_staged_dictionary, prepare_staging_slot, validate_dictionary,
        ANDROID_DICTIONARY_ASSET, ECDICT_BYTES,
    },
    error::CommandError,
};

/// 插件内部标识；注册的 Kotlin 类位于应用包名下。
const PLUGIN_NAME: &str = "dictionary-asset";
/// 与 tauri.conf.json identifier 对应的应用 Kotlin 包名。
const APP_IDENTIFIER: &str = "io.github.superquail.quailcard";
/// 后台复制 asset 的 Kotlin 类名。
const PLUGIN_CLASS: &str = "DictionaryAssetPlugin";
/// Kotlin 插件暴露的命令名。
const COPY_COMMAND: &str = "copyAsset";

/// 把插件注册结果放入 Tauri 状态，供词典懒准备逻辑克隆使用。
#[derive(Clone)]
pub(crate) struct DictionaryAssetHandle(PluginHandle<Wry>);

/// 从 Rust 发给 Kotlin 插件的后台复制参数。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyDictionaryAssetArgs {
    /// 相对 Android assets 根目录的源文件名。
    asset_path: String,
    /// 应用私有目录中的临时目标绝对路径。
    destination_path: String,
}

/// 创建并注册 Android 词典资产插件，setup 时把调用句柄交给词典状态持有。
pub(crate) fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new(PLUGIN_NAME)
        .setup(|app, api| {
            let handle = api.register_android_plugin(APP_IDENTIFIER, PLUGIN_CLASS)?;
            app.manage(DictionaryAssetHandle(handle));
            Ok(())
        })
        .build()
}

/// 发起后台资产复制并等待 Kotlin 工作线程返回，不在主线程读取文件。
async fn copy_asset_to(handle: &DictionaryAssetHandle, target: &Path) -> Result<(), String> {
    let destination_path = target
        .to_str()
        .ok_or_else(|| "词典暂存路径不是有效 UTF-8".to_string())?
        .to_string();
    let args = CopyDictionaryAssetArgs {
        asset_path: ANDROID_DICTIONARY_ASSET.to_string(),
        destination_path,
    };
    let _: serde_json::Value = handle
        .0
        .run_mobile_plugin_async(COPY_COMMAND, args)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// 把后端细节写入日志，并返回不包含本地路径的词典准备失败提示。
fn preparation_error(detail: impl std::fmt::Display) -> CommandError {
    eprintln!("DICTIONARY_PREPARE_ERROR(detail): {detail}");
    CommandError::new(
        "DICTIONARY_PREPARE_FAILED",
        "内置词典首次准备失败，请确认设备有足够存储空间后重试",
    )
}

/// 校验已落盘词典，缺失或无效时调用 Kotlin 工作线程复制，再校验提交并打开。
pub(crate) async fn prepare_android_dictionary(
    handle: DictionaryAssetHandle,
    target: PathBuf,
) -> Result<rusqlite::Connection, CommandError> {
    let check_target = target.clone();
    let existing =
        tokio::task::spawn_blocking(move || validate_dictionary(&check_target, ECDICT_BYTES))
            .await
            .map_err(preparation_error)?;

    if let Err(error) = existing {
        eprintln!("DICTIONARY_ANDROID_EXISTING_INVALID(detail): {error}");

        let slot_target = target.clone();
        let staging = tokio::task::spawn_blocking(move || prepare_staging_slot(&slot_target))
            .await
            .map_err(preparation_error)?
            .map_err(preparation_error)?;

        copy_asset_to(&handle, &staging)
            .await
            .map_err(preparation_error)?;

        let staging_for_commit = staging.clone();
        let target_for_commit = target.clone();
        tokio::task::spawn_blocking(move || {
            commit_staged_dictionary(&staging_for_commit, &target_for_commit, ECDICT_BYTES)
        })
        .await
        .map_err(preparation_error)?
        .map_err(preparation_error)?;
    }

    tokio::task::spawn_blocking(move || open_connection(&target))
        .await
        .map_err(preparation_error)?
}
