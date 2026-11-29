/**
 * 纯函数 PCM16 WAV 编码器：将浏览器 AudioContext 采集的 Float32 音频重采样为 16kHz 单声道 16-bit PCM WAV。
 *
 * 契约：与 DeepSeek `/v1/tools/asr`（8 MiB / 120s）及本地 Whisper CLI 输入格式完全兼容；
 * 16kHz 单声道 PCM16 每秒仅占 32 KB，120 秒约 3.84 MB，远低于 8 MiB 上限。
 */

/** 目标采样率：16 kHz（兼顾人声清晰度与中英术语识别，且直接匹配 Whisper 原生输入）。 */
export const TARGET_SAMPLE_RATE = 16_000;
/** 单段录音自动切段上限（秒）：对齐 DeepSeek ASR 120 秒限制。 */
export const MAX_RECORD_SECONDS = 120;
/** 接近上限时的温和提醒时间（秒）。 */
export const WARN_RECORD_SECONDS = 110;
/** 后端硬上限（字节）：8 MiB。 */
export const MAX_VOICE_BYTES = 8 * 1024 * 1024;

/** 合并多段 Float32 采样缓冲为连续数组。 */
export function concatFloat32(chunks: Float32Array[]): Float32Array {
  let total = 0;
  for (const chunk of chunks) total += chunk.length;
  const merged = new Float32Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.length;
  }
  return merged;
}

/** 将任意采样率的 Float32 音频线性重采样为 16kHz Int16 PCM。 */
export function downsampleToPcm16(
  samples: Float32Array,
  sourceSampleRate: number,
  targetSampleRate = TARGET_SAMPLE_RATE,
): Int16Array {
  if (samples.length === 0 || sourceSampleRate <= 0 || targetSampleRate <= 0) {
    return new Int16Array(0);
  }
  if (sourceSampleRate === targetSampleRate) {
    return floatToInt16(samples);
  }
  const ratio = sourceSampleRate / targetSampleRate;
  const outLength = Math.max(1, Math.floor(samples.length / ratio));
  const out = new Int16Array(outLength);
  for (let i = 0; i < outLength; i += 1) {
    const pos = i * ratio;
    const left = Math.floor(pos);
    const right = Math.min(samples.length - 1, left + 1);
    const frac = pos - left;
    const sample = samples[left] * (1 - frac) + samples[right] * frac;
    out[i] = clampToInt16(sample);
  }
  return out;
}

/** 将归一化 Float32 采样阵列直接量化为 Int16。 */
function floatToInt16(samples: Float32Array): Int16Array {
  const out = new Int16Array(samples.length);
  for (let i = 0; i < samples.length; i += 1) {
    out[i] = clampToInt16(samples[i]);
  }
  return out;
}

/** 钳制单个采样值到 [-1, 1] 并转换为有符号 16-bit PCM。 */
function clampToInt16(sample: number): number {
  const clamped = Math.max(-1, Math.min(1, sample));
  return clamped < 0 ? Math.round(clamped * 0x8000) : Math.round(clamped * 0x7fff);
}

/** 写入标准 44 字节 RIFF/WAVE 头与单声道 16-bit PCM 数据。 */
export function encodePcm16Wav(pcm: Int16Array, sampleRate = TARGET_SAMPLE_RATE): Uint8Array {
  const dataBytes = pcm.length * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);

  writeAscii(view, 0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeAscii(view, 8, "WAVE");
  writeAscii(view, 12, "fmt ");
  view.setUint32(16, 16, true); // PCM fmt chunk length
  view.setUint16(20, 1, true); // PCM format
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true); // byte rate = sampleRate * channels * bytesPerSample
  view.setUint16(32, 2, true); // block align
  view.setUint16(34, 16, true); // bits per sample
  writeAscii(view, 36, "data");
  view.setUint32(40, dataBytes, true);

  let offset = 44;
  for (let i = 0; i < pcm.length; i += 1) {
    view.setInt16(offset, pcm[i], true);
    offset += 2;
  }
  return new Uint8Array(buffer);
}

/** 将字节数组安全编码为 Base64（分块处理避免超大音频触发参数栈溢出）。 */
export function uint8ArrayToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

/** 向 DataView 指定偏移写入 ASCII 标识符。 */
function writeAscii(view: DataView, offset: number, text: string): void {
  for (let i = 0; i < text.length; i += 1) {
    view.setUint8(offset + i, text.charCodeAt(i));
  }
}
