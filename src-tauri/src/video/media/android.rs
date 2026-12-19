//! Android 原生音频解码桥：Rust AudioExtractor 通过 Tauri mobile plugin 调用 Kotlin。
//!
//! Kotlin 命令在主线程只做参数解析和投递，真正的 MediaExtractor/MediaCodec
//! 解码在工作线程执行；Rust 轮询终态，取消必须等待 Kotlin 确认停止。

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    Manager, Wry,
};

use crate::error::CommandError;

use super::android_job::{drive_export, NativeAudioJob, NativeExportStatus};
use super::temporary::Temporary;
use super::{AudioExtractor, CancelHandle, VideoFuture};

/// 插件名必须唯一，不能使用 Tauri 保留名。
const PLUGIN_NAME: &str = "quail-audio";
/// Kotlin 插件类所在的包；与 gen/android 中实际包名同步。
const PLUGIN_IDENTIFIER: &str = "io.github.superquail.quailcard.audio";
/// Kotlin 插件类名。
const PLUGIN_CLASS: &str = "AudioDecodePlugin";
/// 查询设备 AAC 解码器。
const PROBE_COMMAND: &str = "probeDecoder";
/// 登记并后台启动一次 WAV 导出。
const START_COMMAND: &str = "startExport";
/// 轮询一次导出终态。
const POLL_COMMAND: &str = "pollExport";
/// 请求取消导出。
const CANCEL_COMMAND: &str = "cancelExport";

/// 调用 Kotlin 的 managed 句柄；克隆便宜，不持有任何解码资源。
#[derive(Clone)]
pub(crate) struct AndroidAudioBridge(PluginHandle<Wry>);

impl AndroidAudioBridge {
    /// 从 managed 桥创建一次性的 AudioExtractor；每个任务独立使用同一插件句柄。
    pub(crate) fn extractor(&self) -> AndroidAudioExtractor {
        AndroidAudioExtractor {
            bridge: self.clone(),
        }
    }

    /// 询问 Kotlin 是否存在可用的 AAC 解码器；桥失败按不可用记录，不向 UI 透传原文。
    pub(crate) async fn decoder_available(&self) -> Result<bool, CommandError> {
        let response: ProbeResponse = self
            .0
            .run_mobile_plugin_async(PROBE_COMMAND, ProbeArgs {})
            .await
            .map_err(|error| {
                eprintln!("VIDEO_ANDROID_AUDIO_PROBE(detail): {error}");
                unavailable()
            })?;
        Ok(response.available)
    }
}

/// 生成与 Rust 轮询状态机对接的原生导出任务。
impl NativeAudioJob for AndroidAudioBridge {
    /// 启动任务只等待 Kotlin 入队确认；长时解码由 Kotlin 工作线程承担。
    fn start<'a>(
        &'a self,
        job_id: &'a str,
        input: &'a Path,
        output: &'a Path,
    ) -> VideoFuture<'a, ()> {
        Box::pin(async move {
            let args = StartArgs {
                job_id: job_id.to_string(),
                input_path: path_text(input)?,
                output_path: path_text(output)?,
            };
            let _: serde_json::Value = self
                .0
                .run_mobile_plugin_async(START_COMMAND, args)
                .await
                .map_err(|error| bridge_failed("start", error))?;
            Ok(())
        })
    }

    /// 把 Kotlin 字符串终态收窄为白名单枚举，未知值绝不当作成功。
    fn poll<'a>(&'a self, job_id: &'a str) -> VideoFuture<'a, NativeExportStatus> {
        Box::pin(async move {
            let args = JobArgs {
                job_id: job_id.to_string(),
            };
            let response: PollResponse = self
                .0
                .run_mobile_plugin_async(POLL_COMMAND, args)
                .await
                .map_err(|error| bridge_failed("poll", error))?;
            match response.state.as_str() {
                "running" => Ok(NativeExportStatus::Running),
                "completed" => Ok(NativeExportStatus::Completed),
                "cancelled" => Ok(NativeExportStatus::Cancelled),
                "failed" => Ok(NativeExportStatus::Failed(response.error_code)),
                _ => Ok(NativeExportStatus::Failed(None)),
            }
        })
    }

    /// 仅请求取消；Rust 仍会继续轮询到 Cancelled 终态后才删除临时文件。
    fn cancel<'a>(&'a self, job_id: &'a str) -> VideoFuture<'a, ()> {
        Box::pin(async move {
            let args = JobArgs {
                job_id: job_id.to_string(),
            };
            let _: serde_json::Value = self
                .0
                .run_mobile_plugin_async(CANCEL_COMMAND, args)
                .await
                .map_err(|error| bridge_failed("cancel", error))?;
            Ok(())
        })
    }
}

/// Android 的 AudioExtractor：与 Ffmpeg 保持同一取消、临时文件和发布语义。
pub(crate) struct AndroidAudioExtractor {
    bridge: AndroidAudioBridge,
}

impl AudioExtractor for AndroidAudioExtractor {
    /// 预检由原生解码器探测决定，不读取 ffmpeg/whisper 的用户路径。
    fn ensure_available<'a>(&'a self) -> VideoFuture<'a, ()> {
        Box::pin(async move {
            if self.bridge.decoder_available().await? {
                Ok(())
            } else {
                Err(unavailable())
            }
        })
    }

    /// 写同目录临时 WAV，轮询到 Kotlin 确认完成并确认取消未置位后才原子替换目标。
    fn export_wav<'a>(
        &'a self,
        input: &'a Path,
        output: &'a Path,
        cancel: CancelHandle,
    ) -> VideoFuture<'a, ()> {
        Box::pin(async move {
            let temporary = Temporary::beside(output, "wav");
            let job_id = uuid::Uuid::now_v7().to_string();
            drive_export(&self.bridge, &job_id, input, &temporary.0, &cancel).await?;
            // drive_export 已检查一次；rename 前再确认，取消不能发布已完成文件。
            if cancel() {
                return Err(cancelled());
            }
            if !temporary.0.is_file() {
                return Err(decode_failed());
            }
            tokio::fs::rename(&temporary.0, output).await?;
            Ok(())
        })
    }
}

/// 创建并注册 Android 音频插件，setup 阶段把桥句柄放进 managed state。
pub(crate) fn plugin() -> TauriPlugin<Wry> {
    Builder::<Wry>::new(PLUGIN_NAME)
        .setup(|app, api| {
            let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, PLUGIN_CLASS)?;
            app.manage(AndroidAudioBridge(handle));
            Ok(())
        })
        .build()
}

/// 把探测结果压成组件状态需要的布尔值；探测失败由 Kotlin/桥日志留痕。
pub(crate) async fn probe_available(bridge: &AndroidAudioBridge) -> bool {
    bridge.decoder_available().await.unwrap_or(false)
}

/// 传给 Kotlin startExport 的序列化参数。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartArgs {
    job_id: String,
    input_path: String,
    output_path: String,
}

/// 只带任务标识的轮询/取消参数。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JobArgs {
    job_id: String,
}

/// 无参数探测请求。
#[derive(Serialize)]
struct ProbeArgs {}

/// Kotlin probeDecoder 的返回。
#[derive(Deserialize)]
struct ProbeResponse {
    available: bool,
}

/// Kotlin pollExport 的返回；errorCode 可为空或未知，由 Rust 白名单映射。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PollResponse {
    state: String,
    #[serde(default)]
    error_code: Option<String>,
}

/// 路径要经 JSON 过桥，必须能表示为 UTF-8；应用私有任务路径正常都满足。
fn path_text(path: &Path) -> Result<String, CommandError> {
    path.to_str().map(str::to_owned).ok_or_else(decode_failed)
}

/// 桥调用失败只记录后端细节，前端拿到稳定的安全错误。
fn bridge_failed(action: &str, error: impl std::fmt::Display) -> CommandError {
    eprintln!("VIDEO_ANDROID_AUDIO_BRIDGE({action}): {error}");
    decode_failed()
}

/// 普通解码失败的安全提示。
fn decode_failed() -> CommandError {
    CommandError::new(
        "VIDEO_DECODE_FAILED",
        "音频解码失败，请尝试其他清晰度或稍后重试",
    )
}

/// 无可用 AAC 解码器时的可操作提示。
fn unavailable() -> CommandError {
    CommandError::new(
        "VIDEO_AUDIO_DECODER_UNAVAILABLE",
        "当前设备缺少可用的音频解码组件，请升级系统后重试",
    )
}

/// 与流水线一致的取消错误。
fn cancelled() -> CommandError {
    CommandError::new("VIDEO_CANCELLED", "已停止视频任务")
}
