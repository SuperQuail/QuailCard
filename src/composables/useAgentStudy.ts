import { reactive, watch } from "vue";
import * as progress from "../api/agentLearning";
import * as study from "../api/agentStudy";
import { compactContext } from "../api/agentContext";
import { isTauri } from "../api/backend";
import type { LearningRecord, LearningSettings, LearningState } from "../domain/agentLearning";
import { expandAgentScope } from "../domain/agentScope";
import { agentState as agent } from "../services/stores/agentStore";
import { activeProviderId } from "../services/stores/providerStore";
import { notes, notePersistence } from "../services/stores/noteStore";
import { coordinateAgentWrite, undoAgentChange } from "../services/agentFiles";
import { agentReviewsBusy } from "../services/agentReview";
import { resolveError } from "../utils/errorMessage";

/** 独立的学习操作不复用聊天发送入口，避免覆盖未发送的文字、图片和资料范围。 */
export function useAgentStudy(notify: (text: string) => void) {
  const state = reactive({
    learning: null as LearningState | null,
    loading: false, updating: false, compacting: false,
    phase: "idle" as "idle" | "preparing" | "saving" | "undoing",
    result: null as { path: string; changeId: string; unchanged: boolean } | null,
    error: "", learningError: "",
  });
  let epoch = 0, reading = 0;
  let request: string | undefined;
  let lastWord = "";
  /** 只有明确无引用时后端才接收代表全库的空范围。 */
  function scope(): string[] { return expandAgentScope(agent.selectedPaths, notes.value); }
  /** 只接受最近一次同会话、同范围的读取结果。 */
  async function refresh(): Promise<void> {
    if (!agent.open || !agent.session) return;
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
  /** 由调用方和后端共同撤销准备过程，迟到的成功回包也无法触发保存。 */
  function cancel(): void {
    if (state.phase !== "preparing" || !request) return;
    const id = request;
    request = undefined;
    state.phase = "idle";
    void study.cancelStudyNote(id).catch(() => undefined);
  }
  watch([() => agent.open, () => agent.session?.id, () => JSON.stringify(agent.selectedPaths), activeProviderId], () => {
    epoch++; reading++; cancel(); lastWord = "";
    Object.assign(state, { learning: null, result: null, phase: "idle", loading: false, updating: false, compacting: false, error: "", learningError: "" });
    // 恢复会话时范围和身份会连续赋值，延迟至同一批状态更新完成再读取，避免先查全库。
    const at = epoch;
    queueMicrotask(() => { if (epoch === at) void refresh(); });
  }, { immediate: true, flush: "sync" });
  watch(() => agent.sending, (busy, previous) => { if (!busy && previous) void refresh(); });
  /** 文档列表变化时同步可见范围，目录失效不得继续展示旧摘要。 */
  watch(notes, () => { if (agent.open && agent.selectedPaths.length) { state.learning = null; void refresh(); } });

  /** 生成期间允许阅读，只有短暂提交阶段和编辑器自动保存互斥。 */
  async function generate(): Promise<void> {
    const session = agent.session;
    if (!session || agent.loading || agent.sending || state.compacting || state.phase !== "idle") return;
    state.error = "";
    if (agentReviewsBusy()) { state.error = "请等待当前复习提交完成。"; return; }
    if (!session.messages.some(m => m.kind === "review" || (m.kind === "text" && m.content.trim()))) {
      state.error = "这次会话还没有学习内容，学完一段再来整理吧。"; return;
    }
    if (!isTauri()) { state.error = "生成学习笔记需要在桌面应用中打开知识库。"; return; }
    const at = epoch, id = crypto.randomUUID();
    const current = () => at === epoch && request === id && agent.session?.id === session.id;
    request = id;
    state.result = null; state.phase = "preparing";
    try {
      await notePersistence.flushAll();
      if (!current()) return;
      const paths = scope();
      const draft = await study.prepareStudyNote(session.id, activeProviderId.value, paths, id);
      if (!current()) { if (draft.id) void study.cancelStudyNote(draft.id).catch(() => undefined); return; }
      if (draft.unchanged) {
        state.result = { path: draft.path, unchanged: true, changeId: "" };
        return;
      }
      if (JSON.stringify(paths) !== JSON.stringify(scope())) throw new Error("引用范围已改变，请重新整理。");
      state.phase = "saving";
      await coordinateAgentWrite(async () => {
        if (!current()) return;
        const change = await study.saveStudyNote(draft.id);
        if (current()) state.result = { path: change.path, changeId: change.id, unchanged: false };
      });
      if (current()) await refresh();
    } catch (error) {
      if (current()) state.error = resolveError(error);
      void study.cancelStudyNote(id).catch(() => undefined);
    } finally { if (current()) { request = undefined; state.phase = "idle"; } }
  }
  /** 撤销使用后端保存的操作身份，避免前端重放旧正文覆盖用户编辑。 */
  async function undo(): Promise<void> {
    const result = state.result, at = epoch;
    if (!result?.changeId || state.phase !== "idle") return;
    state.phase = "undoing"; state.error = "";
    try {
      await undoAgentChange(result.changeId);
      if (at === epoch) { state.result = null; notify("已撤销本次笔记写入"); await refresh(); }
    } catch (error) { if (at === epoch) state.error = resolveError(error); }
    finally { if (at === epoch) state.phase = "idle"; }
  }
  /** 压缩只替换请求窗口，主会话历史完整保留。 */
  async function compact(): Promise<void> {
    const id = agent.session?.id, at = epoch;
    if (!id || state.compacting || agent.sending || agent.loading || state.phase !== "idle") return;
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
  return { state, refresh, generate, undo, cancel, compact, translate, lookup,
    settings: (settings: LearningSettings) => manage(() => progress.saveLearningSettings(settings)),
    update: (record: LearningRecord) => manage(() => progress.updateLearningRecord(record)),
    remove: (id: string) => manage(() => progress.deleteLearningRecord(id)),
    clear: () => manage(progress.clearLearningCache),
  };
}
export type AgentStudyFlow = ReturnType<typeof useAgentStudy>;
