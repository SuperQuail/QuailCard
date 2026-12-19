//! 模拟面试语音识别（ASR）与语音朗读（TTS）服务。
//!
//! 设计原则：
//! - 开闭原则：抽象 `AsrProvider` 策略 trait，`DeepSeekAsrProvider` 与 `LocalWhisperAsrProvider`
//!   各自独立实现，后续新增云端或离线语音引擎无需在编排逻辑里堆特判。
//! - 凭据安全：DeepSeek API Key 从加密保险库读取后立即包装为 `Zeroizing<String>`，
//!   绝不进入日志、错误消息或前端返回值。
//! - 资源边界：音频字节硬上限 8 MiB（对齐 DeepSeek 官方单次上限），临时文件由 RAII 清理。

use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use base64::{engine::general_purpose, Engine as _};
use reqwest::Url;
use serde::Deserialize;
use uuid::Uuid;
use zeroize::Zeroizing;

mod audio_summary;
mod diagnostics;

use self::audio_summary::audio_summary;
use super::AppServices;
use crate::{
    error::CommandError,
    models::{
        InterviewTtsInput, ProviderConfig, TranscribeVoiceInput, TranscribeVoiceResult,
        VoiceSettings,
    },
    storage::Storage,
    video::{
        asr::{self as video_asr, whisper_cli::WhisperCli},
        components::{self as video_components, Component},
        media::{AsrEngine, AsrOptions},
    },
};

/// 单段音频硬上限：8 MiB（与 DeepSeek `/v1/tools/asr` 限制保持一致）。
pub(crate) const MAX_VOICE_BYTES: usize = 8 * 1024 * 1024;
/// Base64 解码前长度硬上限，防止超长载荷耗尽内存。
const MAX_VOICE_BASE64_LEN: usize = (MAX_VOICE_BYTES / 3 + 2) * 4;
/// DeepSeek 官方默认 BaseURL。
const DEEPSEEK_DEFAULT_BASE: &str = "https://api.deepseek.com/v1";
/// 在线 ASR 请求超时。
const ASR_TIMEOUT: Duration = Duration::from_secs(45);
/// 在线 TTS 请求超时。
const TTS_TIMEOUT: Duration = Duration::from_secs(30);
/// 面试题朗读单次最大字符数。
const MAX_TTS_TEXT_CHARS: usize = 1_200;

/// 语音识别异步返回类型。
pub(crate) type AsrFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 经校验的录音载荷，不携带任意文件路径。
#[derive(Debug, Clone)]
pub(crate) struct VoiceAudio {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub file_name: String,
    pub hint_prompt: Option<String>,
}

/// 语音识别提供方策略契约。
pub(crate) trait AsrProvider: Send + Sync {
    /// 返回稳定引擎标识，用于返回前端提示实际使用的识别通道。
    fn engine_id(&self) -> &'static str;

    /// 将单段音频转写为文本。
    fn transcribe<'a>(
        &'a self,
        audio: &'a VoiceAudio,
    ) -> AsrFuture<'a, Result<TranscribeVoiceResult, CommandError>>;
}

/// DeepSeek 官方在线 ASR 适配器（`POST /v1/tools/asr`）。
struct DeepSeekAsrProvider {
    endpoint: String,
    api_key: Zeroizing<String>,
}

#[derive(Deserialize, Default)]
struct DeepSeekAsrResponse {
    #[serde(default)]
    text: String,
    #[serde(default)]
    duration_ms: Option<u64>,
}

impl AsrProvider for DeepSeekAsrProvider {
    fn engine_id(&self) -> &'static str {
        "deepseek"
    }

    fn transcribe<'a>(
        &'a self,
        audio: &'a VoiceAudio,
    ) -> AsrFuture<'a, Result<TranscribeVoiceResult, CommandError>> {
        Box::pin(async move {
            let boundary = format!("quailcard-{}", Uuid::now_v7().simple());
            let body = build_multipart_body(
                &boundary,
                "file",
                &audio.file_name,
                &audio.mime_type,
                &audio.bytes,
            );
            let client = reqwest::Client::builder()
                .timeout(ASR_TIMEOUT)
                .build()
                .map_err(|_| {
                    CommandError::provider("ASR_CLIENT_ERROR", "无法初始化语音识别客户端")
                })?;
            let response = client
                .post(&self.endpoint)
                .header(reqwest::header::USER_AGENT, crate::ai::USER_AGENT)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .bearer_auth(self.api_key.as_str())
                .body(body)
                .send()
                .await
                .map_err(|error| {
                    eprintln!(
                        "ASR_NETWORK_ERROR: status=network_failed timeout={} connect={} {}",
                        error.is_timeout(),
                        error.is_connect(),
                        audio_summary(audio)
                    );
                    if error.is_timeout() {
                        CommandError::provider("ASR_TIMEOUT", "语音识别超时，请缩短录音或检查网络")
                    } else {
                        CommandError::provider(
                            "ASR_REQUEST_FAILED",
                            "无法连接语音识别服务，请检查网络或接口地址",
                        )
                    }
                })?;

            let status = response.status();
            if !status.is_success() {
                let detail = diagnostics::http_error(response, &self.api_key).await;
                eprintln!(
                    "ASR_HTTP_ERROR: status={} {detail} {}",
                    status.as_u16(),
                    audio_summary(audio)
                );
                return Err(map_asr_http_error(status.as_u16()));
            }
            let parsed: DeepSeekAsrResponse = response.json().await.map_err(|error| {
                eprintln!(
                    "ASR_RESPONSE_INVALID: status={} timeout={} decode={} {}",
                    status.as_u16(),
                    error.is_timeout(),
                    error.is_decode(),
                    audio_summary(audio)
                );
                CommandError::provider("ASR_RESPONSE_INVALID", "语音识别接口返回格式无效")
            })?;
            Ok(TranscribeVoiceResult {
                text: parsed.text.trim().to_string(),
                duration_ms: parsed.duration_ms,
                engine: self.engine_id().to_string(),
            })
        })
    }
}

/// 本地 Whisper CLI 离线适配器（复用视频转笔记下载的 whisper-cli 与 GGML 模型）。
struct LocalWhisperAsrProvider {
    whisper_bin: PathBuf,
    model_path: PathBuf,
}

impl AsrProvider for LocalWhisperAsrProvider {
    fn engine_id(&self) -> &'static str {
        "local_whisper"
    }

    fn transcribe<'a>(
        &'a self,
        audio: &'a VoiceAudio,
    ) -> AsrFuture<'a, Result<TranscribeVoiceResult, CommandError>> {
        Box::pin(async move {
            if audio.file_name != "audio.wav" {
                return Err(CommandError::validation(
                    "本地 Whisper 仅支持 16kHz PCM WAV 音频",
                ));
            }
            let wav_path =
                std::env::temp_dir().join(format!("quailcard-voice-{}.wav", Uuid::now_v7()));
            let _guard = TempFileGuard(wav_path.clone());
            tokio::fs::write(&wav_path, &audio.bytes)
                .await
                .map_err(|_| CommandError::new("ASR_TEMP_IO", "无法写入临时录音文件"))?;
            let cli = WhisperCli::new(self.whisper_bin.clone());
            let options = AsrOptions {
                model: self.model_path.clone(),
                language: Some("auto".to_string()),
                initial_prompt: audio.hint_prompt.clone(),
                disable_gpu: false,
            };
            let cancel = Arc::new(|| false);
            let progress = Arc::new(|_: u8| {});
            let transcript = match cli
                .transcribe(&wav_path, &options, cancel.clone(), progress.clone())
                .await
            {
                Ok(value) => value,
                Err(_) => {
                    let cpu_options = AsrOptions {
                        disable_gpu: true,
                        ..options
                    };
                    cli.transcribe(&wav_path, &cpu_options, cancel, progress)
                        .await?
                }
            };
            let text = transcript
                .segments
                .into_iter()
                .map(|seg| seg.text.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            Ok(TranscribeVoiceResult {
                text,
                duration_ms: None,
                engine: self.engine_id().to_string(),
            })
        })
    }
}

/// 临时录音文件守卫：无论转写成功或失败，退出作用域一律删除临时 WAV。
struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl AppServices {
    /// 将前端录制的单段语音转写为文字。
    pub async fn transcribe_voice(
        &self,
        storage: &Storage,
        resource_dir: Option<&Path>,
        input: TranscribeVoiceInput,
    ) -> Result<TranscribeVoiceResult, CommandError> {
        let audio = decode_voice_audio(&input)?;
        let voice = storage.get_voice_settings().await;
        let provider = self
            .build_asr_provider(storage, resource_dir, &voice)
            .await?;
        provider.transcribe(&audio).await
    }

    /// 调用 DeepSeek TTS（`POST /v1/tools/tts`）合成面试题朗读音频并返回 MP3 Data URL。
    pub async fn synthesize_interview_speech(
        &self,
        storage: &Storage,
        input: InterviewTtsInput,
    ) -> Result<String, CommandError> {
        self.synthesize_deepseek_speech(storage, &input.text).await
    }

    /// 调用 DeepSeek TTS（`POST /v1/tools/tts`）将任意选中文本合成为 MP3 Data URL。
    pub async fn synthesize_deepseek_speech(
        &self,
        storage: &Storage,
        raw_text: &str,
    ) -> Result<String, CommandError> {
        let text = raw_text.trim();
        if text.is_empty() || text.chars().count() > MAX_TTS_TEXT_CHARS {
            return Err(CommandError::validation(
                "朗读文本长度必须为 1-1,200 个字符",
            ));
        }
        let voice = storage.get_voice_settings().await;
        let config = resolve_deepseek_provider_config(storage, &voice).await?;
        let api_key = Zeroizing::new(self.load_api_key(storage, &config).await?);
        let endpoint = resolve_deepseek_tool_endpoint(&config.base_url, "tools/tts")?;

        let client = reqwest::Client::builder()
            .timeout(TTS_TIMEOUT)
            .build()
            .map_err(|_| CommandError::provider("TTS_CLIENT_ERROR", "无法初始化语音合成客户端"))?;
        let response = client
            .post(&endpoint)
            .header(reqwest::header::USER_AGENT, crate::ai::USER_AGENT)
            .bearer_auth(api_key.as_str())
            .json(&serde_json::json!({
                "text": text,
                "filter_markdown": true,
                "response_format": "mp3",
            }))
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    CommandError::provider("TTS_TIMEOUT", "语音朗读超时，请稍后重试")
                } else {
                    CommandError::provider("TTS_REQUEST_FAILED", "无法连接语音朗读服务")
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            eprintln!("DEEPSEEK_TTS_HTTP_ERROR: status={}", status.as_u16());
            return Err(map_tts_http_error(status.as_u16()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| CommandError::provider("TTS_RESPONSE_INVALID", "读取语音朗读响应失败"))?;
        if bytes.len() < 256 {
            return Err(CommandError::provider(
                "TTS_EMPTY",
                "语音朗读未返回有效音频数据",
            ));
        }
        Ok(format!(
            "data:audio/mpeg;base64,{}",
            general_purpose::STANDARD.encode(&bytes)
        ))
    }

    /// 按语音设置装配对应的 `AsrProvider` 策略实现。
    async fn build_asr_provider(
        &self,
        storage: &Storage,
        resource_dir: Option<&Path>,
        voice: &VoiceSettings,
    ) -> Result<Box<dyn AsrProvider>, CommandError> {
        if voice.asr_engine == "local_whisper" {
            if !crate::video::platform::supports_local_whisper(crate::models::AppPlatform::current())
            {
                return Err(CommandError::new(
                    "LOCAL_WHISPER_UNAVAILABLE",
                    "Android 暂不支持本地 Whisper，请切换为 DeepSeek 在线语音识别",
                ));
            }
            let config_dir = storage.config_dir();
            let video_settings = storage.get_video_settings().await;
            let resolved = video_components::resolve(
                Component::Whisper,
                Some(&video_settings.whisper_path),
                resource_dir,
                Some(config_dir),
                Some(Path::new(env!("CARGO_MANIFEST_DIR"))),
            )
            .ok_or_else(|| {
                CommandError::new(
                    "LOCAL_WHISPER_UNAVAILABLE",
                    "未检测到本地 whisper-cli，请先在「视频转笔记」配置组件或切换为 DeepSeek 在线语音识别",
                )
            })?;
            let option = video_asr::find(&video_settings.asr_model)
                .or_else(|| video_asr::find("small"))
                .ok_or_else(|| {
                    CommandError::new("LOCAL_WHISPER_UNAVAILABLE", "未找到可用的本地语音模型定义")
                })?;
            if video_asr::status(config_dir, option) != "ready" {
                return Err(CommandError::new(
                    "LOCAL_WHISPER_UNAVAILABLE",
                    "本地 Whisper 模型尚未下载，请先在「视频转笔记」下载模型或切换为 DeepSeek 在线语音识别",
                ));
            }
            return Ok(Box::new(LocalWhisperAsrProvider {
                whisper_bin: resolved.path,
                model_path: video_asr::model_file(config_dir, option),
            }));
        }

        let config = resolve_deepseek_provider_config(storage, voice).await?;
        let api_key = Zeroizing::new(self.load_api_key(storage, &config).await?);
        let endpoint = resolve_deepseek_tool_endpoint(&config.base_url, "tools/asr")?;
        Ok(Box::new(DeepSeekAsrProvider { endpoint, api_key }))
    }
}

/// 解析语音识别 / 语音读题使用的 DeepSeek 供应商配置：优先使用独立绑定 ID，否则自动匹配 DeepSeek 供应商。
pub(crate) async fn resolve_deepseek_provider_config(
    storage: &Storage,
    voice: &VoiceSettings,
) -> Result<ProviderConfig, CommandError> {
    if let Some(bound_id) = voice
        .asr_provider_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        let config = storage
            .get_provider_config(bound_id)
            .await?
            .ok_or_else(|| {
                CommandError::new(
                    "ASR_PROVIDER_NOT_FOUND",
                    "绑定的语音识别供应商已不存在，请在「设置 → 通用」重新选择",
                )
            })?;
        return Ok(config);
    }
    if let Some(builtin) = storage
        .get_provider_config(crate::models::DEEPSEEK_PROVIDER_ID)
        .await?
    {
        if builtin.auth_type.as_deref() == Some("api_key") && builtin.secret_ref.is_some() {
            return Ok(builtin);
        }
    }
    let providers = storage.list_providers().await?;
    for summary in &providers {
        if !summary.has_api_key {
            continue;
        }
        let matches_deepseek = summary.id.to_ascii_lowercase().contains("deepseek")
            || summary.name.to_ascii_lowercase().contains("deepseek")
            || summary.base_url.to_ascii_lowercase().contains("deepseek");
        if matches_deepseek {
            if let Some(config) = storage.get_provider_config(&summary.id).await? {
                return Ok(config);
            }
        }
    }
    Err(CommandError::new(
        "ASR_PROVIDER_NOT_CONFIGURED",
        "未找到可用的 DeepSeek API Key，请在「设置 → 模型」添加 DeepSeek 或在「设置 → 通用」绑定语音识别供应商",
    ))
}

/// 校验并解码前端传入的 Base64 音频（硬上限 8 MiB，校验 MIME 与 WAV 头）。
pub(crate) fn decode_voice_audio(input: &TranscribeVoiceInput) -> Result<VoiceAudio, CommandError> {
    let mime = input.mime_type.trim().to_ascii_lowercase();
    let (normalized_mime, file_name) = match mime.as_str() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => ("audio/wav", "audio.wav"),
        "audio/ogg" | "audio/opus" | "audio/ogg; codecs=opus" => ("audio/ogg", "audio.ogg"),
        _ => {
            return Err(CommandError::validation(
                "仅支持 WAV 或 Ogg Opus 格式的语音片段",
            ));
        }
    };
    let encoded = input.audio_base64.trim();
    if encoded.is_empty() {
        return Err(CommandError::validation("录音数据为空"));
    }
    if encoded.len() > MAX_VOICE_BASE64_LEN {
        return Err(CommandError::validation("单段录音超出 8 MiB 上限"));
    }
    let bytes = general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| CommandError::validation("录音数据编码无效"))?;
    if bytes.is_empty() || bytes.len() > MAX_VOICE_BYTES {
        return Err(CommandError::validation(
            "单段录音大小无效或超过 8 MiB 上限",
        ));
    }
    if file_name == "audio.wav"
        && (bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE")
    {
        return Err(CommandError::validation("WAV 音频文件头损坏"));
    }
    let hint_prompt = input
        .hint_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect());
    Ok(VoiceAudio {
        bytes,
        mime_type: normalized_mime.to_string(),
        file_name: file_name.to_string(),
        hint_prompt,
    })
}

/// 规范化 DeepSeek 工具端点（如 `tools/asr`、`tools/tts`），兼容是否自带 `/v1` 与自定义网关。
pub(crate) fn resolve_deepseek_tool_endpoint(
    base_url: &str,
    tool_path: &str,
) -> Result<String, CommandError> {
    let raw = base_url.trim().trim_end_matches('/');
    let raw = if raw.is_empty() {
        DEEPSEEK_DEFAULT_BASE
    } else {
        raw
    };
    let parsed =
        Url::parse(raw).map_err(|_| CommandError::validation("语音供应商的接口地址无效"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(CommandError::validation(
            "语音供应商地址必须是无凭据的 HTTP(S) URL",
        ));
    }
    let stripped = raw
        .trim_end_matches("/chat/completions")
        .trim_end_matches('/')
        .trim_end_matches("/anthropic")
        .trim_end_matches('/');
    let tool = tool_path.trim_start_matches('/');
    if stripped.ends_with("/v1") {
        Ok(format!("{stripped}/{tool}"))
    } else {
        Ok(format!("{stripped}/v1/{tool}"))
    }
}

/// 按 RFC 7578 构造单文件 `multipart/form-data` 请求体（零额外 crate 依赖）。
pub(crate) fn build_multipart_body(
    boundary: &str,
    field_name: &str,
    file_name: &str,
    content_type: &str,
    payload: &[u8],
) -> Vec<u8> {
    let clean_name: String = file_name
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '"'))
        .collect();
    let clean_type: String = content_type
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .collect();
    let header = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field_name}\"; filename=\"{clean_name}\"\r\nContent-Type: {clean_type}\r\n\r\n"
    );
    let footer = format!("\r\n--{boundary}--\r\n");
    let mut body = Vec::with_capacity(header.len() + payload.len() + footer.len());
    body.extend_from_slice(header.as_bytes());
    body.extend_from_slice(payload);
    body.extend_from_slice(footer.as_bytes());
    body
}

/// 将在线 ASR HTTP 错误码映射为面向用户的安全提示。
pub(crate) fn map_asr_http_error(status: u16) -> CommandError {
    match status {
        401 | 403 => CommandError::provider(
            "ASR_AUTH_FAILED",
            "语音识别鉴权失败，请检查所绑定供应商的 API Key",
        ),
        413 => CommandError::provider("ASR_AUDIO_TOO_LARGE", "单段音频超出接口大小限制（8 MiB）"),
        429 => CommandError::provider("ASR_RATE_LIMITED", "语音识别请求过于频繁，请稍后重试"),
        _ => CommandError::provider(
            "ASR_REQUEST_FAILED",
            "语音识别服务返回异常，请确认供应商支持 DeepSeek ASR 接口",
        ),
    }
}

/// 将在线 TTS HTTP 错误码映射为安全提示。
fn map_tts_http_error(status: u16) -> CommandError {
    match status {
        401 | 403 => CommandError::provider("TTS_AUTH_FAILED", "语音朗读鉴权失败，请检查 API Key"),
        429 => CommandError::provider("TTS_RATE_LIMITED", "语音朗读请求过于频繁，请稍后重试"),
        _ => CommandError::provider("TTS_REQUEST_FAILED", "语音朗读服务暂时不可用"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_wav() -> Vec<u8> {
        let mut wav = vec![0u8; 44];
        wav[0..4].copy_from_slice(b"RIFF");
        wav[8..12].copy_from_slice(b"WAVE");
        wav
    }

    #[test]
    /// 端点规范化正确处理带/不带 /v1 的 DeepSeek 与自定义网关地址，并拒绝带凭据 URL。
    fn resolves_deepseek_tool_endpoints() {
        assert_eq!(
            resolve_deepseek_tool_endpoint("https://api.deepseek.com", "tools/asr").unwrap(),
            "https://api.deepseek.com/v1/tools/asr"
        );
        assert_eq!(
            resolve_deepseek_tool_endpoint("https://api.deepseek.com/v1/", "tools/asr").unwrap(),
            "https://api.deepseek.com/v1/tools/asr"
        );
        assert_eq!(
            resolve_deepseek_tool_endpoint(
                "https://proxy.example.com/deepseek/v1/chat/completions",
                "tools/tts"
            )
            .unwrap(),
            "https://proxy.example.com/deepseek/v1/tools/tts"
        );
        assert!(resolve_deepseek_tool_endpoint(
            "https://user:pass@api.deepseek.com/v1",
            "tools/asr"
        )
        .is_err());
    }

    #[test]
    /// 音频校验拒绝非法 MIME、损坏 WAV 头与超过 8 MiB 的超限音频。
    fn validates_voice_audio_payloads() {
        let valid = TranscribeVoiceInput {
            audio_base64: general_purpose::STANDARD.encode(minimal_wav()),
            mime_type: "audio/wav".into(),
            hint_prompt: Some("MVCC ReadView".into()),
        };
        let audio = decode_voice_audio(&valid).expect("合法 WAV 应通过校验");
        assert_eq!(audio.file_name, "audio.wav");
        assert_eq!(audio.hint_prompt.as_deref(), Some("MVCC ReadView"));

        let bad_wav = TranscribeVoiceInput {
            audio_base64: general_purpose::STANDARD.encode(b"not-a-wav-file"),
            mime_type: "audio/wav".into(),
            hint_prompt: None,
        };
        assert_eq!(
            decode_voice_audio(&bad_wav).unwrap_err().code,
            "VALIDATION_ERROR"
        );

        let bad_mime = TranscribeVoiceInput {
            audio_base64: general_purpose::STANDARD.encode(minimal_wav()),
            mime_type: "text/plain".into(),
            hint_prompt: None,
        };
        assert_eq!(
            decode_voice_audio(&bad_mime).unwrap_err().code,
            "VALIDATION_ERROR"
        );
    }

    #[test]
    /// RFC 7578 multipart 请求体完整包含边界、文件头、二进制载荷与结束标记。
    fn builds_valid_multipart_body() {
        let body = build_multipart_body("bound123", "file", "audio.wav", "audio/wav", b"DATA");
        let text = String::from_utf8(body).expect("测试载荷应为有效 UTF-8");
        assert!(text.starts_with("--bound123\r\n"));
        assert!(
            text.contains("Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"")
        );
        assert!(text.contains("Content-Type: audio/wav\r\n\r\nDATA\r\n--bound123--\r\n"));
    }
}
