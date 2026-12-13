import { readonly, shallowRef } from "vue";
import { synthesizeTextSpeech } from "../api/backend";
import { splitSpeechChunks, type SpeechChunksResult } from "../domain/speechText";
import { resolveError, resolveErrorCode } from "../utils/errorMessage";

export type TextSpeechStatus = "idle" | "loading" | "playing" | "paused" | "error" | "waiting";

/** 对外只暴露当前段，余文在用户确认前仅由本地会话保管。 */
export interface TextSpeechSnapshot {
  owner?: symbol;
  status: TextSpeechStatus;
  currentIndex: number;
  totalChunks: number;
  currentText: string;
  hasMore: boolean;
  rate: number;
  progress: number;
  error: string;
}

export interface TextSpeechOptions {
  owner?: symbol;
  plainText?: boolean;
  highlight?: import("./speechHighlight").SpeechHighlight;
  synthesize?: (text: string) => Promise<string>;
  createAudio?: (src: string) => AudioLike;
  onNotice?: (message: string) => void;
  onError?: (message: string) => void;
}

/** 原生 Audio 与离线测试桩共用的播放接口。 */
export interface AudioLike {
  play(): Promise<void> | void;
  pause(): void;
  currentTime: number;
  readonly duration?: number;
  playbackRate?: number;
  ontimeupdate?: (() => void) | null;
  onended: (() => void) | null;
  onerror: (() => void) | null;
}

type Synthesis = { src: string } | { error: unknown };
interface Session {
  batch: SpeechChunksResult;
  options: TextSpeechOptions;
  prefetch?: { index: number; result: Promise<Synthesis> };
  finish: () => void;
}

const idle: TextSpeechSnapshot = {
  status: "idle", currentIndex: 0, totalChunks: 0, currentText: "", hasMore: false,
  rate: 1, progress: 0, error: "",
};
const state = shallowRef(idle);
export const textSpeechState = readonly(state);
const externalStoppers = new Set<() => void>();
let session: Session | undefined;
let audio: AudioLike | HTMLAudioElement | undefined;
let segmentId = 0;
let playId = 0;

/** 登记复习等其他音频通道，返回注销函数。 */
export function registerExternalSpeechStop(stopper: () => void): () => void {
  externalStoppers.add(stopper);
  return () => { externalStoppers.delete(stopper); };
}

/** 开始新朗读时先让其他通道释放音频。 */
export function stopExternalSpeech(except?: () => void): void {
  for (const stopper of externalStoppers) if (stopper !== except) stopper();
}

/** 先使迟到事件失效，再解绑定并暂停，避免 pause 引起的 play 拒绝污染新段。 */
function releaseSegment(): void {
  segmentId++;
  playId++;
  session?.options.highlight?.clear();
  const previous = audio;
  audio = undefined;
  if (!previous) return;
  previous.onended = previous.onerror = previous.ontimeupdate = null;
  previous.pause();
}

/** 页面销毁只释放自己的任务；无 owner 的全局停止也供复习通道调用。 */
export function stopTextSpeech(owner?: symbol): void {
  if (owner && owner !== state.value.owner) return;
  releaseSegment();
  session?.finish();
  session = undefined;
  state.value = idle;
}

/** 将预取失败转换成普通结果，到达该段才展示错误，取消后也不会有未处理拒绝。 */
async function synthesize(current: Session, index: number): Promise<Synthesis> {
  try {
    const request = current.options.synthesize ?? synthesizeTextSpeech;
    const src = await request(current.batch.chunks[index]);
    return src ? { src } : { error: null };
  } catch (error) {
    return { error };
  }
}

/** 失败保留段号与后续文本，浏览器原始错误不直接展示。 */
function fail(id: number, error?: unknown): void {
  if (id !== segmentId || !session) return;
  releaseSegment();
  const message = (resolveErrorCode(error) && resolveError(error)) || "朗读失败，请重试本段";
  state.value = { ...state.value, status: "error", error: message };
  session.finish();
  session.options.onError?.(message);
}

/** play 可能在暂停、恢复甚至切段后才结算；同一音频只接受最后一次播放意图。 */
function play(element: AudioLike | HTMLAudioElement): void {
  const id = segmentId;
  const attempt = ++playId;
  state.value = { ...state.value, status: "playing" };
  try {
    Promise.resolve(element.play()).then(() => {
      if (audio !== element || state.value.status === "paused") element.pause();
    }, () => {
      if (attempt === playId) fail(id);
    });
  } catch {
    fail(id);
  }
}

/** 暂停时保留当前时间和预取结果。 */
export function pauseTextSpeech(): void {
  if (!audio || state.value.status !== "playing") return;
  playId++;
  state.value = { ...state.value, status: "paused" };
  audio.pause();
}

/** 使用原音频继续，不重新合成。 */
export function resumeTextSpeech(): void {
  if (audio && state.value.status === "paused") play(audio);
}

/** 倍速立即用于当前段，并随会话传给后续段。 */
export function setTextSpeechRate(rate: number): void {
  if (!session || !Number.isFinite(rate) || rate < 0.5 || rate > 2) return;
  if (audio) audio.playbackRate = rate;
  state.value = { ...state.value, rate };
}

/** 每段只预取本批下一段；批末主动结算调用方，等待显式续读。 */
function advance(current: Session, index: number, id: number): void {
  if (id !== segmentId) return;
  if (index + 1 < current.batch.chunks.length) {
    startSegment(current, index + 1);
  } else if (current.batch.remainder) {
    releaseSegment();
    state.value = { ...state.value, status: "waiting", progress: 1 };
    current.finish();
  } else {
    stopTextSpeech();
  }
}

/** 每次跳转都分配独立标识，即使回到同一段也不能接受旧请求的音频。 */
function startSegment(current: Session, index: number): void {
  const { chunks, remainder } = current.batch;
  if (!chunks[index]) return;
  releaseSegment();
  const id = segmentId;
  state.value = {
    owner: current.options.owner, status: "loading", currentIndex: index + 1, totalChunks: chunks.length,
    currentText: chunks[index], hasMore: Boolean(remainder), rate: state.value.rate,
    progress: index / chunks.length, error: "",
  };
  const pending = current.prefetch?.index === index ? current.prefetch.result : synthesize(current, index);
  if (current.prefetch?.index !== index + 1) current.prefetch = undefined;
  void pending.then((result) => {
    if (id !== segmentId) return;
    if ("error" in result) return fail(id, result.error);
    try {
      const element = current.options.createAudio?.(result.src) ?? new Audio(result.src);
      audio = element;
      element.playbackRate = state.value.rate;
      element.onended = () => advance(current, index, id);
      element.onerror = () => fail(id);
      element.ontimeupdate = () => {
        const duration = element.duration;
        if (id !== segmentId || !duration || !Number.isFinite(duration)) return;
        const fraction = Math.min(1, Math.max(0, element.currentTime / duration));
        state.value = { ...state.value, progress: (index + fraction) / chunks.length };
      };
      current.options.highlight?.show(chunks, index);
      play(audio);
      if (id === segmentId && index + 1 < chunks.length && !current.prefetch) {
        current.prefetch = { index: index + 1, result: synthesize(current, index + 1) };
      }
    } catch {
      fail(id);
    }
  });
}

/** 在已确认的批次内切段，边界处不触发请求。 */
export function moveTextSpeech(delta: -1 | 1): void {
  if (session) startSegment(session, state.value.currentIndex - 1 + delta);
}

/** 失败结果不会缓存，重试只合成当前段。 */
export function retryTextSpeech(): void {
  if (session && state.value.status === "error") startSegment(session, state.value.currentIndex - 1);
}

/** 余文已经清洗过，不再把批次边界误判为 Markdown 文档开头。 */
export function continueTextSpeech(): void {
  if (!session || state.value.status !== "waiting") return;
  session.batch = splitSpeechChunks(session.batch.remainder, undefined, undefined, true);
  startSegment(session, 0);
}

/** 返回值只等待本次连续播放；停止、替换、出错和等待确认都会立即结算，独立于后端响应。 */
export function speakSelectedText(rawText: string, options: TextSpeechOptions = {}): Promise<void> {
  stopTextSpeech();
  const batch = splitSpeechChunks(rawText, undefined, undefined, options.plainText);
  if (!batch.chunks.length) {
    options.onNotice?.("所选内容没有可朗读的文字");
    return Promise.resolve();
  }
  stopExternalSpeech();
  if (batch.truncated) options.onNotice?.("本批最多朗读 6,000 字，播完可继续余文");
  return new Promise<void>((finish) => {
    session = { batch, options, finish };
    startSegment(session, 0);
  });
}
