import { onScopeDispose, reactive, watch } from "vue";
import * as progress from "../api/agentLearning";
import * as study from "../api/agentStudy";
import { compactContext } from "../api/agentContext";
import { isTauri } from "../api/backend";
import type { LearningRecord, LearningSettings, LearningState } from "../domain/agentLearning";
import { expandAgentScope } from "../domain/agentScope";
import { agentState as agent } from "../services/stores/agentStore";
import { vaultPath } from "../services/stores/vaultStore";
import { activeProviderId, providers } from "../services/stores/providerStore";
import { notes, notePersistence } from "../services/stores/noteStore";
import { coordinateAgentWrite, undoAgentChange } from "../services/agentFiles";
import { agentReviewsBusy } from "../services/agentReview";
import { hasStudyContent, type StudyProgress, type StudyCall, type StudyRecovery } from "../domain/agentStudy";
import { resolveError, resolveErrorCode } from "../utils/errorMessage";

/** 独立的学习操作不复用聊天发送入口，避免覆盖未发送的文字、图片和资料范围。 */
export function useAgentStudy(notify: (text: string) => void, openExisting?: (path: string) => Promise<void>) {
  const state = reactive({
    learning: null as LearningState | null,
    loading: false, updating: false, compacting: false,
    phase: "idle" as "idle" | "preparing" | "saving" | "undoing",
    progress: null as StudyProgress | null,
    calls: [] as StudyCall[],
    recovery: null as StudyRecovery | null,
    result: null as { path: string; changeId: string; unchanged: boolean } | null,
    error: "", learningError: "",
  });
  let epoch = 0, reading = 0;
  interface Snapshot {
    id: string; sessionId: string; providerId: string; paths: string[]; recreate: boolean;
    draftId?: string;
  }
  let request: Snapshot | undefined;
  let unsubscribe: (() => void) | undefined;
  let listenerVersion = 0;
  let disposed = false;
  let lastWord = "";
  /** 只有明确无引用时后端才接收代表全库的空范围。 */
  function scope(): string[] { return expandAgentScope(agent.selectedPaths, notes.value); }
  /** 只接受最近一次同会话、同范围的读取结果。 */
  async function refresh(): Promise<void> {
    if (disposed || !agent.open || !agent.session) return;
    const id = ++reading;
    state.loading = true;
    state.learningError = "";
    try {
      const data = await progress.learningState(scope());
      if (id === reading) state.learning = data;
    } catch (error) {
      if (id === reading) { state.learning = null; state.learningError = resolveError(error); }
    } finally { if (id === reading) state.loading = false; }
  }
  /** 先撤销本地回调资格，避免同一请求重试后旧监听器继续追加详情。 */
  function stopListening(): void {
    listenerVersion++;
    const stop = unsubscribe;
    unsubscribe = undefined;
    stop?.();
  }
  /** 清理后端快照失败也不能影响新任务或聊天。 */
  function discard(id: string): void {
    void study.cancelStudyNote(id).catch(() => undefined);
  }
  /** 即使保存还在协调队列等待，也先作废本地身份。 */
  function release(): void {
    const previous = request;
    request = undefined;
    stopListening();
    if (previous) discard(previous.draftId || previous.id);
  }
  /** 关闭结果或放弃失败快照时一并释放本轮长文本。 */
  function cancel(): void {
    release();
    Object.assign(state, { phase: "idle", progress: null, calls: [], recovery: null, error: "", result: null });
  }
  /** 范围比较忽略索引的重排，失效引用不能降级为全库。 */
  function scopeKey(): string {
    try { return JSON.stringify(scope().sort()); }
    catch { return "invalid"; }
  }
  /** 身份变化同步截断回包，批量恢复会话后只读取最终范围。 */
  function reset(): void {
    epoch++; reading++; cancel(); lastWord = "";
    Object.assign(state, { learning: null, loading: false, updating: false, compacting: false, learningError: "" });
    const at = epoch;
    queueMicrotask(() => { if (epoch === at) void refresh(); });
  }
  watch([() => agent.open, () => agent.session?.id, () => JSON.stringify(agent.selectedPaths), activeProviderId,
    () => providers.value.find(provider => provider.id === activeProviderId.value)?.model, vaultPath], reset,
    { immediate: true, flush: "sync" });
  watch(() => agent.sending, (busy, previous) => { if (!busy && previous) void refresh(); });
  /** 目录成员增删也会改变授权。自身写入后的重扫保留打开和撤销入口。 */
  watch(scopeKey, () => {
    if (state.result && (state.phase === "saving" || state.phase === "undoing")) {
      reading++; state.loading = false; state.learning = null;
      state.progress = null; state.calls = [];
    } else reset();
  }, { flush: "sync" });
  // 父组件离开时同时使在途的记忆读取、撤销和进度失效。
  onScopeDispose(() => { disposed = true; epoch++; reading++; cancel(); });

  /** 监听注册和编辑器刷新都可能晚于取消，发命令前再次核对身份。 */
  async function prepare(job: Snapshot): Promise<void> {
    state.phase = "preparing";
    await notePersistence.flushAll();
    if (request !== job) return;
    const version = ++listenerVersion;
    // 重试时 requestId 相同，仍需排除前一次注册残留的回调。
    const stop = await study.listenStudyProgress(event => {
      if (request !== job || version !== listenerVersion || event.requestId !== job.id || event.sessionId !== job.sessionId) return;
      const { call, ...counts } = event;
      state.progress = counts;
      if (call) state.calls.push(call);
    });
    if (request !== job || version !== listenerVersion) { stop(); return; }
    unsubscribe = stop;
    const args = [job.sessionId, job.providerId, job.paths, job.id] as const;
    const draft = await (job.recreate ? study.prepareStudyNote(...args, true) : study.prepareStudyNote(...args));
    if (request !== job) { if (draft.id) discard(draft.id); return; }
    stopListening();
    if (draft.unchanged) {
      state.result = { path: draft.path, unchanged: true, changeId: "" };
      await openExisting?.(draft.path);
      return;
    }
    job.draftId = draft.id;
  }
  /** 保存只复用内存草稿。协调层在落盘后仍可能重扫失败，不能再次写入。 */
  async function run(job: Snapshot): Promise<void> {
    request = job;
    state.error = ""; state.recovery = null;
    try {
      if (!job.draftId) await prepare(job);
      if (request !== job || !job.draftId) return;
      const draftId = job.draftId;
      state.phase = "saving";
      await coordinateAgentWrite(async () => {
        if (request !== job) return;
        const change = await study.saveStudyNote(draftId);
        if (request === job) state.result = { path: change.path, changeId: change.id, unchanged: false };
      });
      if (request === job) void refresh();
    } catch (error) {
      if (request !== job) return;
      const code = resolveErrorCode(error);
      if (state.result) state.error = state.result.unchanged ? "未能打开原学习笔记。" : "笔记已保存，刷新知识库失败。";
      else if (code === "AGENT_STUDY_EMPTY") {
        state.error = "当前会话还没有可整理的学习内容。";
      } else if (code === "AGENT_STUDY_CANCELLED") {
        state.recovery = "restart";
        state.error = "上次整理的草稿已失效，请重新整理。";
      } else if (code === "AGENT_NOTE_CONFLICT" || code === "AGENT_STUDY_MISSING") {
        state.recovery = code === "AGENT_NOTE_CONFLICT" ? "restart" : "recreate";
        state.error = state.recovery === "restart" ? "笔记或学习资料已变化，请重新整理。" : "原学习笔记已不存在。";
      } else {
        state.recovery = job.draftId ? "save" : "prepare";
        state.error = resolveError(error) || "整理失败，请重试。";
      }
    } finally {
      if (request === job) {
        stopListening();
        state.phase = "idle";
        if (!state.recovery) request = undefined;
        else if (state.recovery === "restart" || state.recovery === "recreate") release();
      }
    }
  }
  /** 仅新整理抓取当前授权，聊天新增内容不改变已经交给后端的快照。 */
  async function start(recreate: boolean): Promise<void> {
    const session = agent.session;
    if (disposed || !agent.open || !session || agent.loading || state.compacting || state.phase !== "idle") return;
    cancel();
    if (agentReviewsBusy()) { state.error = "请等待当前复习提交完成。"; return; }
    if (!hasStudyContent(session)) { state.error = "这次会话还没有学习内容，学完一段再来整理吧。"; return; }
    if (!isTauri()) { state.error = "生成学习笔记需要在桌面应用中打开知识库。"; return; }
    let paths: string[];
    try { paths = scope(); }
    catch (error) { state.error = resolveError(error); return; }
    await run({ id: crypto.randomUUID(), sessionId: session.id, providerId: activeProviderId.value, paths, recreate });
  }
  /** 常规入口不能隐式授权重建或丢弃待重试草稿。 */
  async function generate(): Promise<void> {
    if (!state.recovery) await start(false);
  }
  /** 只有明确点击对应恢复操作才能重建，准备重试仍使用原始参数。 */
  async function retry(): Promise<void> {
    if (disposed || agent.loading || state.compacting || state.phase !== "idle" || !state.recovery) return;
    if (request) await run(request);
    else await start(state.recovery === "recreate");
  }
  /** 撤销使用后端保存的操作身份，避免前端重放旧正文覆盖用户编辑。 */
  async function undo(): Promise<void> {
    const result = state.result, at = epoch;
    if (!result?.changeId || state.phase !== "idle") return;
    state.phase = "undoing"; state.error = "";
    try {
      await undoAgentChange(result.changeId);
      if (at === epoch) { state.result = null; state.calls = []; state.progress = null; notify("已撤销本次笔记写入"); await refresh(); }
    } catch (error) { if (at === epoch) state.error = resolveError(error); }
    finally { if (at === epoch) state.phase = "idle"; }
  }
  /** 压缩只替换请求窗口，主会话历史完整保留。 */
  async function compact(): Promise<void> {
    const id = agent.session?.id, at = epoch;
    if (!id || state.recovery || state.compacting || agent.sending || agent.loading || state.phase !== "idle") return;
    if (agentReviewsBusy()) { state.error = "请等待当前复习提交完成。"; return; }
    if (!isTauri()) { state.error = "请在桌面应用中压缩上下文。"; return; }
    state.compacting = true; state.error = "";
    try {
      const next = await compactContext(id, activeProviderId.value);
      if (at !== epoch || next.id !== id || agent.session?.id !== id) return;
      agent.session = next;
      const detail = next.contextUsage?.compression;
      notify(detail && detail.beforeTokens > detail.afterTokens ? `已压缩，预计减少 ${detail.beforeTokens - detail.afterTokens} Token` : "当前上下文已足够精简");
    } catch (error) { if (at === epoch) state.error = resolveError(error); }
    finally { if (at === epoch) state.compacting = false; }
  }
  /** 翻译作用于选区本身，不包含完整聊天或草稿。 */
  async function translate(text: string): Promise<string> {
    if (!isTauri()) throw new Error("请在桌面应用中使用选区翻译。");
    return study.translateSelection(activeProviderId.value, text);
  }
  /** 查词只关联当前会话与单词，不自动保存所在对话原文。 */
  async function lookup(word: string, groupPath?: string): Promise<void> {
    if (word) lastWord = word;
    if (!lastWord || !state.learning?.enabled || (!state.learning.trackWords && !groupPath) || !agent.session) return;
    const at = epoch;
    try {
      const paths = scope();
      await progress.recordLearningWord({ word: lastWord, sessionId: agent.session.id, groupPath, sourcePath: paths.length === 1 ? paths[0] : undefined });
      if (at === epoch) await refresh();
    } catch { if (at === epoch) state.learningError = "未能保存查词记录，查词和收词仍可使用。"; }
  }
  /** 管理写入完成后从当前库重读，保留失败信息供用户重试。 */
  async function manage(action: () => Promise<void>): Promise<boolean> {
    if (state.updating) return false;
    if (!isTauri()) { state.learningError = "请在桌面应用中管理学习记录。"; return false; }
    const at = epoch;
    state.updating = true; state.learningError = "";
    try {
      await action();
      if (at !== epoch) return false;
      await refresh();
      return at === epoch;
    } catch (error) { if (at === epoch) state.learningError = resolveError(error); return false; }
    finally { if (at === epoch) state.updating = false; }
  }
  return { state, refresh, generate, retry, undo, cancel, compact, translate, lookup,
    settings: (settings: LearningSettings) => manage(() => progress.saveLearningSettings(settings)),
    update: (record: LearningRecord) => manage(() => progress.updateLearningRecord(record)),
    remove: (id: string) => manage(() => progress.deleteLearningRecord(id)),
    clear: () => manage(progress.clearLearningCache),
  };
}
export type AgentStudyFlow = ReturnType<typeof useAgentStudy>;
