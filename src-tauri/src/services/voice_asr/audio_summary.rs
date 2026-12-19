//! 仅在在线识别失败时检查录音，不输出采样内容、文件名或提示词。

use super::VoiceAudio;

/// 只记录固定格式名。非 WAV 录音不推测采样参数，诊断结果不影响转写。
pub(super) fn audio_summary(audio: &VoiceAudio) -> String {
    let bytes = audio.bytes.len();
    match audio.mime_type.as_str() {
        "audio/wav" => {
            let detail =
                wav_summary(&audio.bytes).unwrap_or_else(|reason| format!("parse={reason}"));
            format!("mime=audio/wav bytes={bytes} {detail}")
        }
        "audio/ogg" => format!("mime=audio/ogg bytes={bytes}"),
        _ => format!("mime=unknown bytes={bytes}"),
    }
}

/// 按前端 wavEncoder.ts 的标准 44 字节头校验布局，避免把扩展块或残缺帧当成采样。
fn wav_summary(bytes: &[u8]) -> Result<String, &'static str> {
    let h = bytes.get(..44).ok_or("truncated")?;
    let u16_at = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    if &h[..4] != b"RIFF" || &h[8..16] != b"WAVEfmt " || u32_at(16) != 16 || &h[36..40] != b"data" {
        return Err("unknown_layout");
    }
    let pcm = &bytes[44..];
    if u32_at(4) as usize != bytes.len() - 8 || u32_at(40) as usize != pcm.len() {
        return Err("size_mismatch");
    }
    let channels = u16_at(22);
    let rate = u64::from(u32_at(24));
    let frame_size = usize::from(channels) * 2;
    if u16_at(20) != 1 || u16_at(34) != 16 || channels == 0 || rate == 0 {
        return Err("invalid_pcm16");
    }
    if usize::from(u16_at(32)) != frame_size || u64::from(u32_at(28)) != rate * frame_size as u64 {
        return Err("invalid_rate_or_alignment");
    }
    if !pcm.len().is_multiple_of(frame_size) {
        return Err("partial_frame");
    }
    // 直接用帧数判定超限，避免向下取整掩盖刚超过 120 秒的片段。
    let frames = (pcm.len() / frame_size) as u64;
    let duration_ms = (frames * 1000).div_ceil(rate);
    let over_120s = frames > 120 * rate;
    let peak = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i16::from_le_bytes(*s).unsigned_abs())
        .max()
        .ok_or("empty")?;
    // 全段峰值低于满量程的 1%（约 -40 dBFS）只提示音量偏低，不做语音判定。
    let near_silent = peak < 328;
    let peak = f64::from(peak) / 32768.0;
    Ok(format!(
        "sample_rate={rate} channels={channels} bits_per_sample=16 duration_ms={duration_ms} \
         over_120s={over_120s} peak={peak:.4} near_silent={near_silent}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 模拟录音器输出的 16 kHz 单声道静音 WAV。
    fn wav(frames: usize) -> Vec<u8> {
        let mut data = b"RIFF....WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        data[4..8].copy_from_slice(&(36 + 2 * frames as u32).to_le_bytes());
        data.extend_from_slice(&16_000u32.to_le_bytes());
        data.extend_from_slice(&32_000u32.to_le_bytes());
        data.extend_from_slice(b"\x02\0\x10\0data");
        data.extend_from_slice(&(2 * frames as u32).to_le_bytes());
        data.resize(44 + 2 * frames, 0);
        data
    }

    #[test]
    /// 仅多一个采样也要标记超限，最小负数的绝对值不可溢出。
    fn measures_duration_and_peak() {
        let exact = wav_summary(&wav(120 * 16_000)).unwrap();
        assert!(exact.contains("duration_ms=120000 over_120s=false peak=0.0000 near_silent=true"));
        let mut extra = wav(120 * 16_000 + 1);
        extra[44..46].copy_from_slice(&i16::MIN.to_le_bytes());
        let result = wav_summary(&extra).unwrap();
        assert!(result.contains("duration_ms=120001 over_120s=true peak=1.0000 near_silent=false"));
    }

    #[test]
    /// 损坏的 WAV 和其他容器不能产生看似正常的时长或泄露录音载荷。
    fn skips_unreliable_audio() {
        assert_eq!(wav_summary(&wav(0)), Err("empty"));
        assert_eq!(wav_summary(&wav(1)[..45]), Err("size_mismatch"));
        assert_eq!(wav_summary(&[]), Err("truncated"));
        let audio = VoiceAudio {
            bytes: b"OggS".to_vec(),
            mime_type: "audio/ogg".into(),
            file_name: "audio.ogg".into(),
            hint_prompt: Some("private".into()),
        };
        assert_eq!(audio_summary(&audio), "mime=audio/ogg bytes=4");
    }
}
