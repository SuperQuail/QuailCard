import { computed, onBeforeUnmount, ref } from "vue";
import * as backend from "../api/backend";
import {
  concatFloat32,
  downsampleToPcm16,
  encodePcm16Wav,
  MAX_RECORD_SECONDS,
  MAX_VOICE_BYTES,
  TARGET_SAMPLE_RATE,
  uint8ArrayToBase64,
  WARN_RECORD_SECONDS,
} from "../domain/wavEncoder";
import type { TranscribeVoiceInput, TranscribeVoiceResult } from "../domain/types";
import { resolveError } from "../utils/errorMessage";

const WAVEFORM_BARS = 12;
const MIN_AUDIO_SAMPLES = Math.floor(TARGET_SAMPLE_RATE * 0.25);

export interface VoiceRecorderOptions {
  /** 单段转写完成回调；isFinal=false 表示满 120s 自动切段续录，应追加文本而不自动提交。 */
  onTranscript: (text: string, isFinal: boolean) => void;
  /** 可选术语提示，供本地 Whisper 改善专有名词命中率。 */
  hintPrompt?: () => string;
  /** 可注入转写实现便于单测；默认走后端 transcribeVoice 命令。 */
  transcribe?: (input: TranscribeVoiceInput) => Promise<TranscribeVoiceResult>;
}

/**
 * 麦克风录音与实时波形 composable：
 * - 实时采集为 16kHz 单声道 16-bit PCM WAV（兼容 DeepSeek ASR 与本地 Whisper）。
 * - 实时驱动 12 柱音量波形，110 秒温和提醒，满 120 秒自动切段转写并无缝续录。
 * - 任意停止、取消或卸载路径均彻底释放麦克风轨道与 AudioContext，杜绝红点常驻。
 */
export function useVoiceRecorder(options: VoiceRecorderOptions) {
  const recording = ref(false);
  const transcribing = ref(false);
  const elapsedSeconds = ref(0);
  const levels = ref<number[]>(Array.from({ length: WAVEFORM_BARS }, () => 0.12));
  const errorMessage = ref("");

  const warningNearLimit = computed(() => recording.value && elapsedSeconds.value >= WARN_RECORD_SECONDS);

  let stream: MediaStream | null = null;
  let audioContext: AudioContext | null = null;
  let sourceNode: MediaStreamAudioSourceNode | null = null;
  let processorNode: ScriptProcessorNode | null = null;
  let analyserNode: AnalyserNode | null = null;
  let silentGain: GainNode | null = null;
  let chunks: Float32Array[] = [];
  let sourceSampleRate = 48_000;
  let tickTimer: number | undefined;
  let rafId = 0;
  let pendingSegments = 0;
  let segmentStartedAt = 0;
  let flushingSegment = false;

  /** 释放麦克风与 Web Audio 节点，确保录音指示灯立即熄灭。 */
  function releaseAudio(): void {
    if (tickTimer !== undefined) {
      window.clearInterval(tickTimer);
      tickTimer = undefined;
    }
    if (rafId) {
      window.cancelAnimationFrame(rafId);
      rafId = 0;
    }
    try {
      processorNode?.disconnect();
      analyserNode?.disconnect();
      sourceNode?.disconnect();
      silentGain?.disconnect();
    } catch {
      // 节点已断开时静默忽略。
    }
    processorNode = null;
    analyserNode = null;
    sourceNode = null;
    silentGain = null;
    if (audioContext) {
      void audioContext.close().catch(() => {});
      audioContext = null;
    }
    if (stream) {
      for (const track of stream.getTracks()) track.stop();
      stream = null;
    }
    levels.value = Array.from({ length: WAVEFORM_BARS }, () => 0.12);
  }

  /** 将当前已采集的 PCM 缓冲切出并送往后端转写；支持自动续录分段与最终结束段。 */
  async function flushCurrentSegment(isFinal: boolean): Promise<void> {
    const captured = chunks;
    chunks = [];
    if (captured.length === 0) return;

    const merged = concatFloat32(captured);
    const pcm = downsampleToPcm16(merged, sourceSampleRate, TARGET_SAMPLE_RATE);
    if (pcm.length < MIN_AUDIO_SAMPLES) {
      if (isFinal) {
        errorMessage.value = "录音时间太短，请说完整句后再结束";
      }
      return;
    }
    const wav = encodePcm16Wav(pcm, TARGET_SAMPLE_RATE);
    if (wav.byteLength > MAX_VOICE_BYTES) {
      errorMessage.value = "单段录音超出 8 MiB 上限";
      return;
    }
    const audioBase64 = uint8ArrayToBase64(wav);
    const transcribeFn = options.transcribe ?? backend.transcribeVoice;

    pendingSegments += 1;
    transcribing.value = true;
    try {
      const result = await transcribeFn({
        audioBase64,
        mimeType: "audio/wav",
        hintPrompt: options.hintPrompt?.() || null,
      });
      const text = result.text.trim();
      if (text) {
        options.onTranscript(text, isFinal);
      } else if (isFinal) {
        errorMessage.value = "未识别到有效语音，请靠近麦克风重试";
      }
    } catch (error) {
      errorMessage.value = resolveError(error);
    } finally {
      pendingSegments = Math.max(0, pendingSegments - 1);
      transcribing.value = pendingSegments > 0;
    }
  }

  /** 逐帧采样 AnalyserNode 频域能量更新 12 根护眼音量柱。 */
  function pumpWaveform(): void {
    if (!recording.value || !analyserNode) return;
    const data = new Uint8Array(analyserNode.frequencyBinCount);
    analyserNode.getByteFrequencyData(data);
    const step = Math.max(1, Math.floor(data.length / WAVEFORM_BARS));
    const next: number[] = [];
    for (let i = 0; i < WAVEFORM_BARS; i += 1) {
      let sum = 0;
      const start = i * step;
      for (let j = 0; j < step && start + j < data.length; j += 1) {
        sum += data[start + j];
      }
      const avg = sum / step / 255;
      next.push(Math.max(0.14, Math.min(1, avg * 1.6)));
    }
    levels.value = next;
    rafId = window.requestAnimationFrame(pumpWaveform);
  }

  /** 请求麦克风权限并开始录音。 */
  async function start(): Promise<void> {
    if (recording.value) return;
    errorMessage.value = "";
    if (!navigator.mediaDevices?.getUserMedia) {
      errorMessage.value = "当前环境不支持麦克风录音";
      return;
    }
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
      });
      const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      audioContext = new AudioCtx();
      sourceSampleRate = audioContext.sampleRate || 48_000;
      sourceNode = audioContext.createMediaStreamSource(stream);
      analyserNode = audioContext.createAnalyser();
      analyserNode.fftSize = 64;
      analyserNode.smoothingTimeConstant = 0.72;
      processorNode = audioContext.createScriptProcessor(4096, 1, 1);
      // 输出静音增益节点，避免麦克风啸叫同时保持 ScriptProcessor 驱动。
      silentGain = audioContext.createGain();
      silentGain.gain.value = 0;

      chunks = [];
      processorNode.onaudioprocess = (event: AudioProcessingEvent) => {
        if (!recording.value) return;
        const channel = event.inputBuffer.getChannelData(0);
        chunks.push(new Float32Array(channel));
      };

      sourceNode.connect(analyserNode);
      analyserNode.connect(processorNode);
      processorNode.connect(silentGain);
      silentGain.connect(audioContext.destination);

      recording.value = true;
      elapsedSeconds.value = 0;
      segmentStartedAt = Date.now();
      pumpWaveform();

      tickTimer = window.setInterval(() => {
        if (!recording.value) return;
        elapsedSeconds.value = Math.floor((Date.now() - segmentStartedAt) / 1000);
        // 满 120 秒自动切段送去转写并无缝续录，回答长系统设计题不丢话。
        if (elapsedSeconds.value >= MAX_RECORD_SECONDS && !flushingSegment) {
          flushingSegment = true;
          segmentStartedAt = Date.now();
          elapsedSeconds.value = 0;
          void flushCurrentSegment(false).finally(() => {
            flushingSegment = false;
          });
        }
      }, 250);
    } catch (error) {
      releaseAudio();
      recording.value = false;
      const msg = error instanceof Error && error.name === "NotAllowedError"
        ? "未获得麦克风权限，请在系统设置中允许应用访问麦克风"
        : resolveError(error);
      errorMessage.value = msg;
    }
  }

  /** 停止录音并将剩余片段送去转写。 */
  async function stop(): Promise<void> {
    if (!recording.value) return;
    recording.value = false;
    releaseAudio();
    await flushCurrentSegment(true);
  }

  /** 取消本次录音并丢弃未转写缓冲。 */
  function cancel(): void {
    recording.value = false;
    chunks = [];
    releaseAudio();
  }

  onBeforeUnmount(() => {
    recording.value = false;
    chunks = [];
    releaseAudio();
  });

  return {
    recording,
    transcribing,
    elapsedSeconds,
    warningNearLimit,
    levels,
    errorMessage,
    start,
    stop,
    cancel,
  };
}
