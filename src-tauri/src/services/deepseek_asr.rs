//! 视频转写的 DeepSeek 在线识别：把导出 WAV 按完整帧分片，逐段上传 `/v1/tools/asr` 并还原时间轴。

use std::{io::SeekFrom, path::Path, time::Duration};

use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use zeroize::Zeroizing;

use super::{
    video_ports::CloudAsr,
    voice_asr::{
        build_multipart_body, map_asr_http_error, resolve_deepseek_provider_config,
        resolve_deepseek_tool_endpoint,
    },
    AppServices,
};
use crate::{
    error::CommandError,
    storage::Storage,
    video::{
        media::{wait_for_cancel, CancelHandle, ProgressHandle},
        transcript::{Segment, Transcript},
    },
};

/// 单次请求的音频时长：16 kHz 单声道 16 位 PCM 约 3.84 MB，低于接口 8 MiB 上限。
const CHUNK_SECONDS: u64 = 120;
/// 在线识别单次请求超时；长分片比单句语音需要更宽裕的上传与识别时间。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

/// 组合根装配的在线识别器：凭据错误延迟到真正需要转写时才返回，不影响有字幕的视频。
pub(crate) struct DeepSeekCloudAsr {
    resolved: Result<DeepSeekAsr, CommandError>,
}

impl DeepSeekCloudAsr {
    /// 复用「设置 → 通用」的语音识别供应商解析 DeepSeek 凭据。
    pub(crate) async fn resolve(storage: &Storage, services: &AppServices) -> Self {
        let resolved: Result<DeepSeekAsr, CommandError> = async {
            let voice = storage.get_voice_settings().await;
            let config = resolve_deepseek_provider_config(storage, &voice).await?;
            let api_key = Zeroizing::new(services.load_api_key(storage, &config).await?);
            let endpoint = resolve_deepseek_tool_endpoint(&config.base_url, "tools/asr")?;
            Ok(DeepSeekAsr { endpoint, api_key })
        }
        .await;
        Self { resolved }
    }
}

impl CloudAsr for DeepSeekCloudAsr {
    /// 转写导出 WAV；任一分片失败即终止，不返回残缺转录。
    fn transcribe<'a>(
        &'a self,
        wav: &'a Path,
        cancel: CancelHandle,
        progress: ProgressHandle,
    ) -> crate::video::media::VideoFuture<'a, Transcript> {
        Box::pin(async move {
            let engine = self.resolved.as_ref().map_err(Clone::clone)?;
            engine.transcribe_wav(wav, &cancel, &progress).await
        })
    }
}

/// DeepSeek 工具接口端点与明文密钥；只在请求头中使用，不进入日志。
struct DeepSeekAsr {
    endpoint: String,
    api_key: Zeroizing<String>,
}

#[derive(Deserialize, Default)]
struct AsrResponse {
    #[serde(default)]
    text: String,
}

/// 已校验的 WAV 布局：保留原始 fmt 载荷，分片只改写 RIFF 与 data 长度。
struct WavLayout {
    fmt: Vec<u8>,
    sample_rate: u32,
    block_align: u16,
    data_offset: u64,
    data_len: u64,
}

impl DeepSeekAsr {
    /// 顺序上传全部分片；时间戳取自分片在原始音频中的完整帧位置。
    async fn transcribe_wav(
        &self,
        wav: &Path,
        cancel: &CancelHandle,
        progress: &ProgressHandle,
    ) -> Result<Transcript, CommandError> {
        let mut file = tokio::fs::File::open(wav)
            .await
            .map_err(|_| invalid_audio())?;
        let file_len = file.metadata().await.map_err(|_| invalid_audio())?.len();
        let layout = read_layout(&mut file, file_len).await?;
        let ranges = chunk_ranges(&layout, CHUNK_SECONDS);
        if ranges.is_empty() {
            return Err(invalid_audio());
        }
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| CommandError::provider("ASR_CLIENT_ERROR", "无法初始化语音识别客户端"))?;
        let bytes_per_second = u64::from(layout.sample_rate) * u64::from(layout.block_align);
        let total = ranges.len();
        let mut segments = Vec::new();
        for (index, (offset, length)) in ranges.into_iter().enumerate() {
            if cancel() {
                return Err(cancelled());
            }
            file.seek(SeekFrom::Start(layout.data_offset + offset))
                .await
                .map_err(|_| invalid_audio())?;
            let mut pcm = vec![0u8; length as usize];
            file.read_exact(&mut pcm)
                .await
                .map_err(|_| invalid_audio())?;
            let chunk = build_chunk_wav(&layout, &pcm);
            let text = tokio::select! {
                biased;
                _ = wait_for_cancel(cancel) => return Err(cancelled()),
                result = self.post_chunk(&client, &chunk) => result?,
            };
            if !text.is_empty() {
                segments.push(Segment {
                    start: offset as f64 / bytes_per_second as f64,
                    end: (offset + length) as f64 / bytes_per_second as f64,
                    text,
                });
            }
            progress(((index + 1) * 100 / total) as u8);
        }
        if segments.is_empty() {
            return Err(CommandError::new(
                "VIDEO_TRANSCRIPT_EMPTY",
                "没有识别到有效语音",
            ));
        }
        Ok(Transcript {
            language: "zh".to_string(),
            source: "deepseek".to_string(),
            segments,
        })
    }

    /// 上传单个 WAV 分片；响应只取转写文本，错误按语音识别接口统一映射。
    async fn post_chunk(
        &self,
        client: &reqwest::Client,
        wav: &[u8],
    ) -> Result<String, CommandError> {
        let boundary = format!("quailcard-{}", uuid::Uuid::now_v7().simple());
        let body = build_multipart_body(&boundary, "file", "audio.wav", "audio/wav", wav);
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
                    "VIDEO_ASR_NETWORK_ERROR: timeout={} connect={}",
                    error.is_timeout(),
                    error.is_connect()
                );
                if error.is_timeout() {
                    CommandError::provider("ASR_TIMEOUT", "视频语音识别超时，请稍后重试")
                } else {
                    CommandError::provider(
                        "ASR_REQUEST_FAILED",
                        "无法连接语音识别服务，请检查网络或接口地址",
                    )
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            eprintln!("VIDEO_ASR_HTTP_ERROR: status={}", status.as_u16());
            return Err(map_asr_http_error(status.as_u16()));
        }
        let parsed: AsrResponse = response.json().await.map_err(|_| {
            CommandError::provider("ASR_RESPONSE_INVALID", "语音识别接口返回格式无效")
        })?;
        Ok(parsed.text.trim().to_string())
    }
}

/// 从 WAV 头部逐块定位 fmt 与 data 区间；仅接受排除扩展块后的 16 位单声道 PCM。
async fn read_layout(file: &mut tokio::fs::File, file_len: u64) -> Result<WavLayout, CommandError> {
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff)
        .await
        .map_err(|_| invalid_audio())?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return Err(invalid_audio());
    }
    let mut position = 12u64;
    let mut format: Option<(Vec<u8>, u32, u16)> = None;
    while position + 8 <= file_len {
        let mut header = [0u8; 8];
        file.read_exact(&mut header)
            .await
            .map_err(|_| invalid_audio())?;
        let size = u64::from(u32::from_le_bytes([
            header[4], header[5], header[6], header[7],
        ]));
        let body = position + 8;
        if body + size > file_len {
            return Err(invalid_audio());
        }
        if &header[..4] == b"fmt " {
            if !(16..=1024).contains(&size) {
                return Err(invalid_audio());
            }
            let mut payload = vec![0u8; size as usize];
            file.read_exact(&mut payload)
                .await
                .map_err(|_| invalid_audio())?;
            let (sample_rate, block_align) = parse_pcm_format(&payload)?;
            format = Some((payload, sample_rate, block_align));
        } else if &header[..4] == b"data" {
            let (fmt, sample_rate, block_align) = format.ok_or_else(invalid_audio)?;
            let data_len = size - size % u64::from(block_align);
            return Ok(WavLayout {
                fmt,
                sample_rate,
                block_align,
                data_offset: body,
                data_len,
            });
        }
        // RIFF 块按偶数字节对齐：跳过块体与补齐字节后再读下一块。
        position = body + size + (size & 1);
        file.seek(SeekFrom::Start(position))
            .await
            .map_err(|_| invalid_audio())?;
    }
    Err(invalid_audio())
}

/// 校验 fmt 载荷为 16 位单声道 PCM（ffmpeg 导出的固定布局），返回采样率与帧字节数。
fn parse_pcm_format(fmt: &[u8]) -> Result<(u32, u16), CommandError> {
    let audio_format = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
    let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
    let block_align = u16::from_le_bytes([fmt[12], fmt[13]]);
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
    if audio_format != 1 || channels != 1 || bits != 16 || block_align != 2 || sample_rate == 0 {
        return Err(invalid_audio());
    }
    Ok((sample_rate, block_align))
}

/// 按完整帧把 data 区切成不超过 `seconds` 的片段；尾片保留剩余帧。
fn chunk_ranges(layout: &WavLayout, seconds: u64) -> Vec<(u64, u64)> {
    let slot = u64::from(layout.sample_rate) * seconds * u64::from(layout.block_align);
    let mut ranges = Vec::new();
    let mut offset = 0;
    while offset < layout.data_len {
        let length = slot.min(layout.data_len - offset);
        ranges.push((offset, length));
        offset += length;
    }
    ranges
}

/// 为分片生成独立 WAV：沿用原 fmt 载荷，只改写 RIFF 与 data 长度。
fn build_chunk_wav(layout: &WavLayout, pcm: &[u8]) -> Vec<u8> {
    let fmt = &layout.fmt;
    let data_len = pcm.len() as u32;
    let riff_len = 4 + 8 + fmt.len() as u32 + 8 + data_len;
    let mut wav = Vec::with_capacity(riff_len as usize + 8);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    wav.extend_from_slice(fmt);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm);
    wav
}

/// 导出音频布局异常；ffmpeg 导出固定格式，正常流程不会触发。
fn invalid_audio() -> CommandError {
    CommandError::new(
        "VIDEO_ASR_AUDIO_INVALID",
        "导出的音频格式无效，无法在线转写",
    )
}

/// 与流水线一致的取消错误。
fn cancelled() -> CommandError {
    CommandError::new("VIDEO_CANCELLED", "已停止视频任务")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 按 RIFF 规则组装测试 WAV；`aux` 时在 fmt 前插入奇数长度的辅助块验证补齐。
    fn wav_bytes(channels: u16, rate: u32, pcm: &[u8], aux: bool) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        fmt.extend_from_slice(&(channels * 2).to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let mut body = Vec::from(*b"WAVE");
        if aux {
            body.extend_from_slice(b"LIST");
            body.extend_from_slice(&3u32.to_le_bytes());
            body.extend_from_slice(b"abc\0");
        }
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend_from_slice(&fmt);
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        body.extend_from_slice(pcm);
        let mut wav = Vec::from(*b"RIFF");
        wav.extend_from_slice(&(body.len() as u32).to_le_bytes());
        wav.extend_from_slice(&body);
        wav
    }

    #[tokio::test]
    /// 跳过辅助块与补齐字节后定位 data 起点，非单声道 PCM 必须拒绝。
    async fn reads_layout_across_padding_and_rejects_non_pcm() {
        let path = std::env::temp_dir().join(format!("qc-deepseek-{}.wav", uuid::Uuid::now_v7()));
        let mut pcm = vec![0u8; 320];
        pcm[0] = 7;
        pcm[1] = 9;
        tokio::fs::write(&path, wav_bytes(1, 16000, &pcm, true))
            .await
            .unwrap();
        let mut file = tokio::fs::File::open(&path).await.unwrap();
        let len = file.metadata().await.unwrap().len();
        let layout = read_layout(&mut file, len).await.unwrap();
        assert_eq!(layout.sample_rate, 16000);
        assert_eq!(layout.block_align, 2);
        assert_eq!(layout.data_len, 320);
        file.seek(SeekFrom::Start(layout.data_offset))
            .await
            .unwrap();
        let mut head = [0u8; 2];
        file.read_exact(&mut head).await.unwrap();
        assert_eq!(head, [7, 9]);

        tokio::fs::write(&path, wav_bytes(2, 16000, &pcm, false))
            .await
            .unwrap();
        let mut file = tokio::fs::File::open(&path).await.unwrap();
        let len = file.metadata().await.unwrap().len();
        assert!(read_layout(&mut file, len).await.is_err());
        tokio::fs::write(&path, b"RIFFshort").await.unwrap();
        let mut file = tokio::fs::File::open(&path).await.unwrap();
        assert!(read_layout(&mut file, 9).await.is_err());
        let _ = tokio::fs::remove_file(&path).await;
    }

    #[test]
    /// 分片按完整帧对齐覆盖全部音频，时间轴从各片起点连续推进。
    fn chunk_ranges_stay_frame_aligned_and_cover_audio() {
        let layout = WavLayout {
            fmt: vec![0; 16],
            sample_rate: 16000,
            block_align: 2,
            data_offset: 0,
            data_len: 160_000,
        };
        let ranges = chunk_ranges(&layout, 2);
        assert_eq!(
            ranges,
            vec![(0, 64_000), (64_000, 64_000), (128_000, 32_000)]
        );
        assert_eq!(
            chunk_ranges(&layout, CHUNK_SECONDS),
            vec![(0, 160_000)],
            "五秒音频应落在同一个默认分片内"
        );
        let empty = WavLayout {
            data_len: 0,
            ..layout
        };
        assert!(chunk_ranges(&empty, CHUNK_SECONDS).is_empty());
    }

    #[test]
    /// 分片 WAV 沿用原 fmt 载荷，RIFF 与 data 长度与实际字节一致。
    fn builds_wav_chunk_with_original_format() {
        let fmt: Vec<u8> = (0..16).collect();
        let layout = WavLayout {
            fmt: fmt.clone(),
            sample_rate: 16000,
            block_align: 2,
            data_offset: 0,
            data_len: 4,
        };
        let wav = build_chunk_wav(&layout, &[1, 2, 3, 4]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize,
            wav.len() - 8
        );
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(&wav[16..20], &16u32.to_le_bytes());
        assert_eq!(&wav[20..36], fmt.as_slice());
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(&wav[40..44], &4u32.to_le_bytes());
        assert_eq!(&wav[44..], &[1, 2, 3, 4]);
    }
}
