import type { ReviewCard, ReviewQueueFilter } from "../domain/types";
import type { ReviewSnapshot } from "./reviewSession";
import { getFilteredReviewQueue } from "./stores/reviewStore";

/** 只按原身份恢复。已作答卡可能不再到期，重新按模式抽样会丢失统计并改变随机顺序。 */
export async function restoreReview(saved: ReviewSnapshot, paths: string[], filter?: ReviewQueueFilter | null): Promise<ReviewSnapshot> {
  const seen = new Set<string>();
  const allowed = new Set(filter?.cardIds);
  const candidates = saved.queue.filter(card => {
    if (!card.id || seen.has(card.id) || (allowed.size && !allowed.has(card.id))) return false;
    if (paths.length && !paths.includes(card.notePath)) return false;
    seen.add(card.id);
    return true;
  }).slice(0, filter?.limit);
  const fresh = candidates.length ? await getFilteredReviewQueue({
    ...filter, paths, mode: "cards", order: "input", limit: undefined,
    cardIds: candidates.map(card => card.id),
  }) : [];
  const byId = new Map(fresh.map(card => [card.id, card]));
  const queue: ReviewCard[] = [];
  const done = new Set(saved.completedIds);
  const next: ReviewSnapshot = {
    queue, index: 0, finished: false, stats: { again: 0, hard: 0, good: 0 }, completedIds: [],
    round: saved.round ?? 0, pendingDurations: {},
    historyStack: [], outcomes: [], pendingAnswers: {}, pendingRatings: {},
  };
  for (const old of candidates) {
    const card = byId.get(old.id);
    if (!card || card.notePath !== old.notePath) continue;
    const rating = saved.pendingRatings?.[card.id], answer = saved.pendingAnswers?.[card.id];
    // 待确认请求必须保留原题、内容版本和调度版本，即使只有题面发生了变化。
    const retry = !done.has(card.id) && (rating !== undefined || answer !== undefined);
    queue.push(retry ? { ...old } : card);
    if (done.has(card.id)) next.completedIds.push(card.id);
    const elapsed = saved.pendingDurations?.[card.id];
    if (!done.has(card.id) && elapsed !== undefined && Number.isSafeInteger(elapsed) && elapsed >= 0) {
      next.pendingDurations![card.id] = elapsed;
    }
    if (rating) next.pendingRatings![card.id] = rating;
    if (answer !== undefined) next.pendingAnswers![card.id] = answer;
  }
  for (const [i, entry] of (saved.historyStack ?? []).entries()) {
    const index = queue.findIndex(card => card.id === entry.cardId);
    if (index < 0 || !done.has(entry.cardId)) continue;
    const card = queue[index], outcome = saved.outcomes?.[i];
    next.historyStack!.push({ ...entry, index });
    next.stats[entry.rating] += 1;
    next.outcomes!.push({ question: card.front, notePath: card.notePath, rating: entry.rating,
      answer: outcome?.notePath === card.notePath && outcome.question === card.front ? outcome.answer : "" });
  }
  if (!saved.historyStack?.length && queue.length === saved.queue.length) next.stats = { ...saved.stats };
  const pending = queue.findIndex(card => !done.has(card.id));
  next.finished = queue.length > 0 && pending < 0;
  next.index = pending < 0 ? Math.max(0, queue.length - 1) : pending;
  return next;
}
