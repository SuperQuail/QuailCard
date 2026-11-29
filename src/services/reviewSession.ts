import { computed, reactive, ref } from "vue";
import * as backend from "../api/backend";
import { getFilteredReviewQueue, getReviewQueue, refreshStats } from "./stores/reviewStore";
import type { AiEvaluationResult, NoteCard, ReviewCard, ReviewQueueFilter, ReviewRating } from "../domain/types";
import { resolveError } from "../utils/errorMessage";

export interface ReviewUndoEntry {
  index: number;
  cardId: string;
  rating: ReviewRating;
  idempotencyKey: string;
}

export interface ReviewSnapshot {
  queue: ReviewCard[]; index: number; finished: boolean;
  stats: Record<ReviewRating, number>; completedIds: string[];
  pendingRatings?: Record<string, ReviewRating>;
  pendingAnswers?: Record<string, string>;
  outcomes?: Array<{ question: string; notePath: string; rating: ReviewRating; answer: string }>;
  historyStack?: ReviewUndoEntry[];
}
export interface ReviewSessionOptions {
  paths: string[]; includeAll: boolean; id: string; saved?: ReviewSnapshot;
  /** 组卷筛选条件；设置后通过后端过滤队列接口拉取，替代单一 notePath。 */
  filter?: ReviewQueueFilter | null;
  /** 仅练习模式（如考前突击）：不提交后端排期写入，仅记录本轮统计与支持撤回。 */
  practiceOnly?: boolean;
  persist?: (snapshot: ReviewSnapshot) => Promise<void>;
}

/** 原复习窗口与 Agent 共用真实队列、评分、幂等键、撤回栈与完成统计。 */
export function createReviewSession(options: ReviewSessionOptions) {
  const loading = ref(false), errorMessage = ref(""), busy = ref(false);
  const queue = ref<ReviewCard[]>(options.saved?.queue ?? []);
  const index = ref(options.saved?.index ?? 0), finished = ref(options.saved?.finished ?? false);
  const stats = reactive<Record<ReviewRating, number>>(options.saved?.stats ?? { again: 0, hard: 0, good: 0 });
  const completedIds = new Set(options.saved?.completedIds ?? []);
  const pendingRatings = { ...options.saved?.pendingRatings };
  const pendingAnswers = { ...options.saved?.pendingAnswers };
  const outcomes = ref(options.saved?.outcomes ?? []);
  const historyStack = ref<ReviewUndoEntry[]>(options.saved?.historyStack ? [...options.saved.historyStack] : []);
  const currentCard = computed(() => queue.value[index.value] ?? null);
  const canUndo = computed(() => historyStack.value.length > 0 && !busy.value);
  let loaded = Boolean(options.saved), round = 0;

  /** UI 状态持久化不执行评分，重开会话只能恢复已经发生的用户动作。 */
  async function persist(): Promise<void> {
    await options.persist?.({
      queue: queue.value,
      index: index.value,
      finished: finished.value,
      stats: { ...stats },
      completedIds: [...completedIds],
      pendingRatings,
      pendingAnswers,
      outcomes: outcomes.value,
      historyStack: historyStack.value,
    });
  }
  /** 队列在开始时固定，恢复时保留原版本以保证评分重试幂等。 */
  async function loadQueue(): Promise<void> {
    if (loaded) {
      if (!finished.value && currentCard.value && completedIds.has(currentCard.value.id)) {
        try { await nextCard(); } catch (error) { errorMessage.value = resolveError(error); }
      }
      return;
    }
    if (loading.value) return;
    loading.value = true; errorMessage.value = "";
    try {
      if (options.filter) {
        queue.value = await getFilteredReviewQueue(options.filter);
      } else {
        const batches = await Promise.all((options.paths.length ? options.paths : [null]).map(path => getReviewQueue(path, options.includeAll)));
        queue.value = [...new Map(batches.flat().map(card => [card.id, card])).values()];
      }
      loaded = true;
      await persist();
    } catch (error) { errorMessage.value = resolveError(error); }
    finally { loading.value = false; }
  }
  /** 当前卡片与版本共同组成幂等身份，同一次提交重试不能换键。 */
  function operation(card: ReviewCard): string { return `${options.id}:${round}:${card.id}:${card.version}`; }
  /** 先记录评分事实再推进界面，重复成功响应不会重复计数。 */
  async function record(card: ReviewCard, rating: ReviewRating, answer = "", idempotencyKey = operation(card)): Promise<void> {
    if (!completedIds.has(card.id)) {
      completedIds.add(card.id); stats[rating] += 1;
      outcomes.value.push({ question: card.front, notePath: card.notePath, rating, answer });
      historyStack.value.push({ index: index.value, cardId: card.id, rating, idempotencyKey });
    }
    await persist();
    if (!options.practiceOnly) {
      await refreshStats();
    }
  }
  /** 自评分仅由用户点击触发，错误保留当前卡片可重试；纯练习模式不落盘改写排期。 */
  async function rate(rating: ReviewRating): Promise<void> {
    const card = currentCard.value;
    if (!card || busy.value || finished.value) return;
    busy.value = true; errorMessage.value = "";
    try {
      const selected = pendingRatings[card.id] ?? rating;
      pendingRatings[card.id] = selected;
      await persist();
      const key = operation(card);
      if (!options.practiceOnly) {
        await backend.submitReview(card.id, selected, card.version, key);
      }
      await record(card, selected, "", key);
      await nextCard();
    } catch (error) { errorMessage.value = resolveError(error); }
    finally { busy.value = false; }
  }
  /** AI 判定复用后端原子评分，纯练习模式下通知后端只判定不推进排期。 */
  async function evaluate(cardId: string, answer: string, version: number): Promise<AiEvaluationResult> {
    const card = currentCard.value;
    if (!card || card.id !== cardId || card.version !== version) throw new Error("当前复习卡片已变化");
    if (busy.value || finished.value) throw new Error("正在处理当前复习提交");
    busy.value = true;
    try {
      const submitted = pendingAnswers[card.id] ?? answer;
      pendingAnswers[card.id] = submitted;
      await persist();
      const key = operation(card);
      const result = options.practiceOnly
        ? await backend.evaluateAnswer(card.id, submitted, card.version, key, true)
        : await backend.evaluateAnswer(card.id, submitted, card.version, key);
      await record(card, result.isCorrect ? "good" : "again", submitted, key);
      return result;
    } finally { busy.value = false; }
  }
  /** AI 判定后人机协同调整最近一次评分：原位重算后端调度并修正本轮统计。 */
  async function overrideLastRating(rating: ReviewRating): Promise<void> {
    const last = historyStack.value[historyStack.value.length - 1];
    const card = currentCard.value;
    if (!last || !card || last.cardId !== card.id || busy.value) return;
    if (last.rating === rating) return;
    busy.value = true; errorMessage.value = "";
    try {
      if (!options.practiceOnly) {
        await backend.overrideLastReviewRating(card.id, last.idempotencyKey, rating);
      }
      stats[last.rating] = Math.max(0, stats[last.rating] - 1);
      stats[rating] += 1;
      last.rating = rating;
      pendingRatings[card.id] = rating;
      const lastOutcome = outcomes.value[outcomes.value.length - 1];
      if (lastOutcome && lastOutcome.question === card.front && lastOutcome.notePath === card.notePath) {
        lastOutcome.rating = rating;
      }
      await persist();
      if (!options.practiceOnly) {
        await refreshStats();
      }
    } catch (error) {
      errorMessage.value = resolveError(error);
      throw error;
    } finally { busy.value = false; }
  }
  /** 撤回最近一次提交的复习评分，退回该卡片并恢复其调度版本。 */
  async function undoLast(): Promise<boolean> {
    const last = historyStack.value[historyStack.value.length - 1];
    if (!last || busy.value) return false;
    busy.value = true; errorMessage.value = "";
    try {
      if (!options.practiceOnly) {
        const restored = await backend.undoLastReview(last.cardId, last.idempotencyKey);
        const target = queue.value[last.index];
        if (target && target.id === last.cardId) {
          target.version = restored.version;
          target.state = restored.schedulerPhase;
        }
      }
      historyStack.value.pop();
      completedIds.delete(last.cardId);
      delete pendingRatings[last.cardId];
      delete pendingAnswers[last.cardId];
      stats[last.rating] = Math.max(0, stats[last.rating] - 1);
      outcomes.value.pop();
      finished.value = false;
      index.value = last.index;
      await persist();
      if (!options.practiceOnly) {
        await refreshStats();
      }
      return true;
    } catch (error) {
      errorMessage.value = resolveError(error);
      return false;
    } finally { busy.value = false; }
  }
  /** 复习现场编辑卡片后热更新队列中的卡片展示字段，不改变其调度状态。 */
  function replaceCard(updated: NoteCard): void {
    const target = queue.value.find((item) => item.id === updated.id);
    if (!target) return;
    target.kind = updated.kind;
    target.front = updated.front;
    target.back = updated.back;
    target.detail = updated.detail;
    target.example = updated.example;
    target.aliases = [...updated.aliases];
    target.rubricPoints = [...updated.rubricPoints];
    target.sourceRef = updated.sourceRef;
    target.source = updated.source ?? null;
    void persist();
  }
  /** 推进只改变会话位置，未作答时不允许跳过生成虚假完成记录。 */
  async function nextCard(): Promise<void> {
    if (!currentCard.value || !completedIds.has(currentCard.value.id)) return;
    if (index.value + 1 >= queue.value.length) finished.value = true;
    else index.value += 1;
    await persist();
  }
  /** 再来一轮重新取得卡片版本，禁止重复提交上一轮快照。 */
  async function restartRound(): Promise<void> {
    round += 1; loaded = false; index.value = 0; finished.value = false; completedIds.clear();
    outcomes.value = [];
    historyStack.value = [];
    for (const key of Object.keys(pendingRatings)) delete pendingRatings[key];
    for (const key of Object.keys(pendingAnswers)) delete pendingAnswers[key];
    Object.assign(stats, { again: 0, hard: 0, good: 0 });
    await loadQueue();
  }
  return {
    loading, errorMessage, busy, queue, index, finished, stats, outcomes, currentCard, canUndo,
    loadQueue, rate, evaluate, overrideLastRating, undoLast, replaceCard, nextCard, restartRound,
  };
}
export type ReviewSessionFlow = ReturnType<typeof createReviewSession>;
