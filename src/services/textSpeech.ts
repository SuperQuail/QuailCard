import { readonly, ref } from "vue";
import { synthesizeTextSpeech } from "../api/backend";
import { splitSpeechChunks } from "../domain/speechText";
import { resolveError } from "../utils/errorMessage";

/** 选中文本朗读播放状态。 */
export type TextSpeechStatus = "idle" | "loading" | "playing" | "paused";

/** 供编辑器状态胶囊与右键菜单展示的只读朗读快照。 */
export interface TextSpeechSnapshot {
  status: TextSpeechStatus;
  currentIndex: number;
  totalChunks: number;
}

/** 可注入的音频工厂与合成函数，便于单测脱离真实音频与网络运行。 */
export interface TextSpeechOptions {
  synthesize?: (text: string) => Promise<string>;
  createAudio?: (src: string) => AudioLike;
  onNotice?: (message: string) => void;
  onError?: (message: string) => void;
}

/** 最小音频接口，测试可用轻量桩替代 HTMLAudioElement。 */
export interface AudioLike {
  play(): Promise<void> | void;
  pause(): void;
  currentTime: number;
  onended: (() => void) | null;
  onerror: (() => void) | null;
}

const state = ref<TextSpeechSnapshot>({
  status: "idle",
  currentIndex: 0,
  totalChunks: 0,
});

/** 外部音频停止器（如复习读题）登记集合，确保全局同一时刻只有一路朗读。 */
const externalStoppers = new Set<() => void>();

let sessionGeneration = 0;
let activeAudio: AudioLike | null = null;

/** 只读朗读状态供组件响应式订阅。 */
export const textSpeechState = readonly(state);

/** 登记外部音频停止回调；返回取消登记函数。 */
export function registerExternalSpeechStop(stopper: () => void): () => void {
  externalStoppers.add(stopper);
  return () => {
    externalStoppers.delete(stopper);
  };
}

/** 通知除当前通道外的其他音频源停止，避免叠音。 */
export function stopExternalSpeech(except?: () => void): void {
  for (const stopper of externalStoppers) {
    if (stopper !== except) stopper();
  }
}

/** 停止当前正在合成或播放的选中文本朗读，并重置状态。 */
export function stopTextSpeech(): void {
  sessionGeneration++;
  if (activeAudio) {
    activeAudio.onended = null;
    activeAudio.onerror = null;
    activeAudio.pause();
    activeAudio.currentTime = 0;
    activeAudio = null;
  }
  state.value = { status: "idle", currentIndex: 0, totalChunks: 0 };
}

/** 暂停正在播放的音频；加载中不支持暂停。 */
export function pauseTextSpeech(): void {
  if (state.value.status !== "playing" || !activeAudio) return;
  activeAudio.pause();
  state.value = { ...state.value, status: "paused" };
}

/** 继续播放已暂停的音频。 */
export async function resumeTextSpeech(): Promise<void> {
  if (state.value.status !== "paused" || !activeAudio) return;
  const generation = sessionGeneration;
  state.value = { ...state.value, status: "playing" };
  try {
    await activeAudio.play();
  } catch {
    if (generation === sessionGeneration) {
      stopTextSpeech();
    }
  }
}

/** 播放单段音频并等待播放自然结束或被中断。 */
function playSegment(
  dataUrl: string,
  generation: number,
  createAudio: (src: string) => AudioLike,
): Promise<boolean> {
  return new Promise((resolve, reject) => {
    if (generation !== sessionGeneration) {
      resolve(false);
      return;
    }
    const audio = createAudio(dataUrl);
    activeAudio = audio;
    let settled = false;
    /** 保证每段音频只结算一次，避免暂停或清理时重复回调。 */
    const finish = (completed: boolean, err?: Error): void => {
      if (settled) return;
      settled = true;
      audio.onended = null;
      audio.onerror = null;
      if (activeAudio === audio) {
        activeAudio = null;
      }
      if (err) reject(err);
      else resolve(completed);
    };
    audio.onended = () => finish(true);
    audio.onerror = () => finish(false, new Error("音频播放失败"));
    Promise.resolve(audio.play()).catch((error) => {
      finish(false, error instanceof Error ? error : new Error(String(error)));
    });
  });
}

/** 包装浏览器原生 Audio 为最小 AudioLike，避免严格 DOM 事件处理器签名冲突。 */
function createBrowserAudio(src: string): AudioLike {
  const element = new Audio(src);
  return {
    play: () => element.play(),
    pause: () => element.pause(),
    get currentTime() { return element.currentTime; },
    set currentTime(value: number) { element.currentTime = value; },
    get onended() { return element.onended as (() => void) | null; },
    set onended(handler: (() => void) | null) { element.onended = handler ? () => handler() : null; },
    get onerror() { return element.onerror as (() => void) | null; },
    set onerror(handler: (() => void) | null) { element.onerror = handler ? () => handler() : null; },
  };
}

/**
 * 调用 DeepSeek TTS 连续朗读选中文本：自动分段、播放当前段时预取下一段，减少停顿。
 *
 * 契约：新一次朗读会立即打断正在进行的朗读与其他页面 TTS；失败时仅通过 onError 回报安全文案。
 */
export async function speakSelectedText(rawText: string, options: TextSpeechOptions = {}): Promise<void> {
  const { chunks, truncated } = splitSpeechChunks(rawText);
  if (chunks.length === 0) {
    options.onNotice?.("所选内容没有可朗读的文字");
    return;
  }

  stopTextSpeech();
  stopExternalSpeech();
  const generation = sessionGeneration;
  const synthesize = options.synthesize ?? synthesizeTextSpeech;
  const createAudio = options.createAudio ?? createBrowserAudio;

  if (truncated) {
    options.onNotice?.("选中文本较长，已截取前 6,000 字朗读");
  }

  // 缓存每段合成 Promise，播放当前段时顺带预取下一段。
  const pending = new Map<number, Promise<string>>();
  /** 按索引触发或复用对应片段的 DeepSeek TTS 合成任务。 */
  const fetchChunk = (index: number): Promise<string> => {
    const existing = pending.get(index);
    if (existing) return existing;
    const promise = synthesize(chunks[index]!);
    // 防止预取在被用户提前取消后产生未捕获拒绝警告。
    promise.catch(() => {});
    pending.set(index, promise);
    return promise;
  };

  try {
    for (let index = 0; index < chunks.length; index++) {
      if (generation !== sessionGeneration) return;
      state.value = {
        status: "loading",
        currentIndex: index + 1,
        totalChunks: chunks.length,
      };
      const dataUrl = await fetchChunk(index);
      if (generation !== sessionGeneration) return;
      if (index + 1 < chunks.length) {
        void fetchChunk(index + 1);
      }
      state.value = {
        status: "playing",
        currentIndex: index + 1,
        totalChunks: chunks.length,
      };
      const completed = await playSegment(dataUrl, generation, createAudio);
      if (!completed || generation !== sessionGeneration) return;
    }
    if (generation === sessionGeneration) {
      stopTextSpeech();
    }
  } catch (error) {
    if (generation === sessionGeneration) {
      stopTextSpeech();
      options.onError?.(resolveError(error));
    }
  }
}
