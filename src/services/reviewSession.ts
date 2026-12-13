import { computed, reactive, ref } from "vue";
import { restoreReview } from "./reviewRestore";
import * as backend from "../api/backend";
import { getFilteredReviewQueue, getReviewQueue, refreshStats } from "./stores/reviewStore";
import type { AiEvaluationResult, NoteCard, ReviewCard, ReviewQueueFilter, ReviewRating } from "../domain/types";
import { resolveError, resolveErrorCode } from "../utils/errorMessage";

export interface ReviewUndoEntry {
  index: number;
  cardId: string;
  rating: ReviewRating;
  idempotencyKey: string;
}

export interface ReviewSnapshot {
  queue: ReviewCard[]; index: number; finished: boolean;
  stats: Record<ReviewRating, number>; completedIds: string[];
  round?: number;
  pendingDurations?: Record<string, number>;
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
  blocked?: boolean;
  persist?: (snapshot: ReviewSnapshot) => Promise<void>;
}

/** 原复习窗口与 Agent 共用真实队列、评分、幂等键、撤回栈与完成统计。 */
export function createReviewSession(options: ReviewSessionOptions) {
  const loading = ref(false), errorMessage = ref(""), busy = ref(false);
  const queue = ref<ReviewCard[]>([]);
  const index = ref(0), finished = ref(false);
  const stats = reactive<Record<ReviewRating, number>>({ again: 0, hard: 0, good: 0 });
  const completedIds = new Set<string>();
  const pendingRatings: Record<string, ReviewRating> = {};
  const pendingAnswers: Record<string, string> = {};
  const outcomes = ref<NonNullable<ReviewSnapshot["outcomes"]>>([]);
  const historyStack = ref<ReviewUndoEntry[]>([]);
  const currentCard = computed(() => queue.value[index.value] ?? null);
  let startedAt = performance.now();
  let pendingDurations: Record<string, number> = {};
  /** 在持久化和判定请求之前截取耗时，重挂载后的重试沿用首次提交值。 */
  function duration(cardId: string, answeredAt = performance.now()): number {
    return pendingDurations[cardId] ??= Math.max(0, Math.round(answeredAt - startedAt));
  }
  const canUndo = computed(() => historyStack.value.length > 0 && !busy.value);
  let saved = options.saved, loaded = false, round = 0;

  /** UI 状态持久化不执行评分，重开会话只能恢复已经发生的用户动作。 */
  async function persist(): Promise<void> {
    await options.persist?.(snapshot());
  }
  /** 重挂载时也按原轮次重新核实卡片状态。 */
  function snapshot(): ReviewSnapshot {
    return {
      queue: queue.value.slice(),
      index: index.value,
      finished: finished.value,
      stats: { ...stats },
      completedIds: [...completedIds],
      round, pendingDurations: { ...pendingDurations },
      pendingRatings: { ...pendingRatings },
      pendingAnswers: { ...pendingAnswers },
      outcomes: outcomes.value,
      historyStack: historyStack.value,
    };
  }
  /** 恢复前清空展示数据，读取失败时不能回退到过期快照或全库。 */
  async function loadQueue(revalidate = false): Promise<void> {
    if (loading.value || busy.value || (loaded && !revalidate)) return;
    if (loaded) saved = snapshot();
    loaded = false;
    loading.value = true; errorMessage.value = "";
    queue.value = []; outcomes.value = []; historyStack.value = []; finished.value = false;
    try {
      const filter = options.filter;
      const paths = options.paths.length ? options.paths.filter(path => !filter?.paths?.length || filter.paths.includes(path)) : filter?.paths ?? [];
      if (options.blocked || (options.paths.length && !paths.length)) throw new Error("当前引用范围内没有可用的复习资料");
      if (saved) {
        const restored = await restoreReview(saved, paths, filter);
        queue.value = restored.queue; index.value = restored.index; finished.value = restored.finished;
        round = restored.round ?? 0;
        pendingDurations = restored.pendingDurations ?? {};
        Object.assign(stats, restored.stats);
        completedIds.clear();
        for (const id of restored.completedIds) completedIds.add(id);
        for (const id of Object.keys(pendingRatings)) delete pendingRatings[id];
        for (const id of Object.keys(pendingAnswers)) delete pendingAnswers[id];
        Object.assign(pendingRatings, restored.pendingRatings);
        Object.assign(pendingAnswers, restored.pendingAnswers);
        outcomes.value = restored.outcomes ?? []; historyStack.value = restored.historyStack ?? [];
        saved = undefined;
      } else if (filter) {
        const cards = await getFilteredReviewQueue(paths.length ? { ...filter, paths } : filter);
        // 展示和保存前再核对范围，避免旧版本后端忽略新增筛选字段时泄漏资料。
        const allowedPaths = new Set(paths), allowedIds = new Set(filter.cardIds);
        queue.value = cards.filter(card => (!allowedPaths.size || allowedPaths.has(card.notePath))
          && (!allowedIds.size || allowedIds.has(card.id))).slice(0, filter.limit);
      } else {
        const batches = await Promise.all((paths.length ? paths : [null]).map(path => getReviewQueue(path, options.includeAll)));
        queue.value = [...new Map(batches.flat().map(card => [card.id, card])).values()];
      }
      loaded = true;
      await persist();
    } catch (error) { errorMessage.value = resolveError(error); }
    finally { startedAt = performance.now(); loading.value = false; }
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
  function clearPending(id: string): void {
    delete pendingRatings[id];
    delete pendingAnswers[id];
    delete pendingDurations[id];
  }
  /** 明确冲突时允许刷新题面，网络异常仍须保留原请求重试。 */
  async function handleConflict(error: unknown, id: string): Promise<void> {
    if (resolveErrorCode(error) !== "REVIEW_CONFLICT") return;
    clearPending(id);
    await persist();
  }
  /** 自评分仅由用户点击触发，错误保留当前卡片可重试；纯练习模式不落盘改写排期。 */
  async function rate(rating: ReviewRating, answer?: string, answeredAt?: number): Promise<void> {
    const card = currentCard.value;
    if (!card || busy.value || finished.value) return;
    busy.value = true; errorMessage.value = "";
    try {
      const selected = pendingRatings[card.id] ?? rating;
      const elapsed = duration(card.id, answeredAt);
      const submitted = pendingAnswers[card.id] ?? answer;
      if (submitted !== undefined) pendingAnswers[card.id] = submitted;
      pendingRatings[card.id] = selected;
      await persist();
      const key = operation(card);
      if (!options.practiceOnly) {
        await backend.submitReview(card.id, selected, card.version, key, elapsed, submitted, card.revision);
      }
      await record(card, selected, submitted, key);
      await nextCard();
    } catch (error) {
      errorMessage.value = resolveError(error);
      await handleConflict(error, card.id);
    }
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
      const elapsed = duration(card.id);
      await persist();
      const key = operation(card);
      const result = await backend.evaluateAnswer(card.id, submitted, card.version, key,
        !!options.practiceOnly, options.practiceOnly ? undefined : elapsed, card.revision);
      await record(card, result.isCorrect ? "good" : "again", submitted, key);
      return result;
    } catch (error) {
      await handleConflict(error, card.id);
      throw error;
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
      delete pendingDurations[last.cardId];
      await persist();
      if (!options.practiceOnly) {
        await refreshStats();
      }
      return true;
    } catch (error) {
      errorMessage.value = resolveError(error);
      return false;
    } finally {
      if (!completedIds.has(last.cardId)) startedAt = performance.now();
      busy.value = false;
    }
  }
  /** 复习现场编辑卡片后热更新队列中的卡片展示字段，不改变其调度状态。 */
  function replaceCard(updated: NoteCard): void {
    const position = queue.value.findIndex(item => item.id === updated.id);
    const target = queue.value[position];
    if (!target) return;
    if (target.revision !== updated.revision) {
      clearPending(target.id);
      if (currentCard.value === target) startedAt = performance.now();
    }
    // 替换对象，避免等待快照持久化的提交读取到新题的 revision。
    queue.value[position] = {
      ...target, revision: updated.revision, kind: updated.kind,
      front: updated.front, back: updated.back, detail: updated.detail, example: updated.example,
      aliases: [...updated.aliases], rubricPoints: [...updated.rubricPoints],
      sourceRef: updated.sourceRef, source: updated.source ?? null,
    };
    void persist();
  }
  /** 推进只改变会话位置，未作答时不允许跳过生成虚假完成记录。 */
  async function nextCard(): Promise<void> {
    if (!currentCard.value || !completedIds.has(currentCard.value.id)) return;
    delete pendingDurations[currentCard.value.id];
    if (index.value + 1 >= queue.value.length) finished.value = true;
    else index.value += 1;
    // 自评换题时按钮仍锁定，等待进度保存结束后再计时。AI 翻页时新题可立即作答。
    const locked = busy.value;
    if (!locked) startedAt = performance.now();
    try { await persist(); }
    finally { if (locked) startedAt = performance.now(); }
  }
  /** 再来一轮重新取得卡片版本，禁止重复提交上一轮快照。 */
  async function restartRound(): Promise<void> {
    if (busy.value || loading.value) return;
    pendingDurations = {}; saved = undefined;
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
    practiceOnly: options.practiceOnly === true, mode: options.filter?.mode,
    loadQueue, rate, evaluate, overrideLastRating, undoLast, replaceCard, nextCard, restartRound,
  };
}
export type ReviewSessionFlow = ReturnType<typeof createReviewSession>;
