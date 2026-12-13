import type {
  AdoptCardsInput,
  AdoptCardsResult,
  CardInput,
  CardKind,
  DictationResult,
  GenerationResult,
  HeatmapDay,
  NoteCard,
  ReviewCard,
  ReviewQueueFilter,
  StudyDashboard,
} from "../../domain/types";
import { tagsOf } from "../../domain/tags";
import { advanceCard, evaluateAnswer, restoreSchedule, studyStats, toReviewCard } from "./scheduling";
import { cardSequence, cards, makeCard, reviewLimits, setCardSequence } from "./state";
import { noteSummaries, toNoteCard } from "./notes";

/**
 * 卡片域演示处理：卡片增删改查、复习队列、组卷筛选、学习看板、听写判定、回答判定与拆卡草稿。
 *
 * 说明：全部为内存演示。调度与判定逻辑见 scheduling.ts（演示级简化）。
 * 不实现真实复习调度或真实 AI 拆卡，仅保证 UI 数据形状正确。
 */

/** 归一化演示卡片类型，允许 vocabulary / qa / cloze。 */
function normalizeMockKind(kind: string): CardKind {
  if (kind === "vocabulary") return "vocabulary";
  if (kind === "cloze") return "cloze";
  return "qa";
}

/** 保存或更新单张卡片。 */
export function saveCard(input: CardInput): NoteCard {
  const existing = input.id ? cards.get(input.id) : undefined;
  const normalizedKind = normalizeMockKind(input.kind);
  if (existing) {
    Object.assign(existing, {
      sourceRef: input.sourceRef ?? existing.sourceRef,
      source: input.source ?? existing.source,
      kind: normalizedKind,
      front: input.front,
      back: input.back,
      detail: input.detail ?? existing.detail,
      example: input.example ?? existing.example,
      aliases: input.aliases ?? existing.aliases,
      rubric: input.rubric ?? existing.rubric,
    });
    return toNoteCard(existing);
  }
  const nextSequence = cardSequence + 1;
  const card = makeCard(input.notePath, normalizedKind, input.front, input.back, input.detail ?? "", input.example ?? "", nextSequence);
  card.sourceRef = input.sourceRef ?? "";
  card.source = input.source ?? null;
  card.aliases = input.aliases ?? [];
  card.rubric = input.rubric ?? [];
  cards.set(card.id, card);
  setCardSequence(nextSequence);
  return toNoteCard(card);
}

/** 删除单张卡片。 */
export function deleteCard(cardId: string): void {
  cards.delete(cardId);
}

/** 查询指定笔记的卡片列表，按 position 升序。 */
export function listNoteCards(notePath: string): NoteCard[] {
  return [...cards.values()]
    .filter((card) => card.notePath === notePath && (card.status === "active" || card.status === "suspended"))
    .sort((a, b) => a.position - b.position)
    .map(toNoteCard);
}

type MaintenanceRequest = Parameters<typeof import("../../api/backend").maintainCard>[0]
  | { name: "list_cards"; args: { path: string; status: ("archived" | "trashed")[]; offset: number; limit: number } };
let revision = 0;
const lastEdit = new Map<string, { undoId: string; restore: () => void }>();

/** 仅预览侧栏单卡操作，每篇笔记只保留上一次状态变动。 */
export function cardMaintenance(request: MaintenanceRequest) {
  const { path } = request.args;
  if (request.name === "list_cards") {
    const { status, offset, limit } = request.args;
    const matches = [...cards.values()]
      .filter((card) => card.notePath === path && card.status === status[0])
      .sort((a, b) => a.position - b.position);
    const end = offset + limit;
    const hasMore = end < matches.length;
    return { items: matches.slice(offset, end).map(toNoteCard), revision, hasMore, nextOffset: hasMore ? end : null };
  }
  if (request.name === "undo_card_edit") {
    const edit = lastEdit.get(path);
    if (!edit || edit.undoId !== request.args.undoId) throw new Error("没有可撤销的操作");
    edit.restore();
    lastEdit.delete(path);
    return { revision: ++revision };
  }
  const card = cards.get(request.args.cardIds[0]);
  if (!card || card.notePath !== path) throw new Error("找不到这张卡片");
  if (request.name === "delete_card" && request.args.mode === "permanent") {
    deleteCard(card.id);
    lastEdit.delete(path);
    return { revision: ++revision };
  }
  const previous = card.status;
  card.status = request.name === "set_card_status" ? request.args.status
    : request.args.mode === "trash" ? "trashed" : "active";
  const undoId = `demo-${++revision}`;
  lastEdit.set(path, { undoId, restore: () => { card.status = previous; } });
  return { revision, undoId };
}

/** 演示采纳保留同一 UUID 与展示字段；真实校验及原子写入由 Rust 实现。 */
export function adoptCards(input: AdoptCardsInput): AdoptCardsResult {
  const result: AdoptCardsResult = { addedIds: [], existingIds: [], duplicateIds: [] };
  for (const draft of input.cards) {
    const fields = draft.fields;
    if (cards.has(draft.draftId)) {
      result.existingIds.push(draft.draftId);
      continue;
    }
    const nextSequence = cardSequence + 1;
    const card = makeCard(input.notePath, draft.kind ?? normalizeMockKind(input.kind), fields.front, fields.back, fields.detail ?? "", fields.example ?? "", nextSequence);
    card.id = draft.draftId;
    card.sourceRef = fields.source ?? "";
    card.source = draft.source;
    card.aliases = (fields.aliases ?? "").split(/[、,，]/).map((item) => item.trim()).filter(Boolean);
    card.rubric = (fields.rubric ?? "").split(/[、,，]/).map((item) => item.trim()).filter(Boolean);
    cards.set(card.id, card);
    setCardSequence(nextSequence);
    result.addedIds.push(card.id);
  }
  return result;
}

/** 读取复习队列，可按笔记过滤，可强制包含未到期卡片。 */
export function getReviewQueue(notePath: string | null, includeAll: boolean, now: number): ReviewCard[] {
  return [...cards.values()]
    .filter((card) => card.status === "active" && (!notePath || card.notePath === notePath) && (includeAll || card.dueAt <= now))
    .sort((left, right) => left.dueAt - right.dueAt || left.position - right.position)
    .map(toReviewCard);
}

/** 按目录/标签/题型/模式筛选复习队列（演示级）。 */
export function getFilteredReviewQueue(filter: ReviewQueueFilter, now: number): ReviewCard[] {
  const summaries = noteSummaries();
  const tagMap = new Map(summaries.map((item) => [item.path, tagsOf(item)]));
  const folder = filter.folder?.trim().replace(/^\/+|\/+$/g, "") || "";
  const tag = filter.tag?.trim().toLowerCase() || "";
  const notePath = filter.notePath?.trim() || "";
  const kinds = (filter.kinds ?? []).filter(Boolean);

  const ids = new Map((filter.cardIds ?? []).map((id, index) => [id, index] as const).reverse());
  const defaults = { due: "due", today: "due", wrong: "weak", weak: "weak", random: "random",
    cards: "input", notes: "source", new: "source", cram: "source" } as const;
  const order = !filter.order || filter.order === "default" ? defaults[filter.mode] : filter.order;
  if ((filter.mode === "cards" || order === "input") && !ids.size) throw new Error("需要 cardIds");
  if (filter.mode === "notes" && !filter.paths?.length && !notePath) throw new Error("需要复习资料");
  let matched = [...cards.values()].filter((card) => {
    if (card.status !== "active") return false;
    if (filter.paths?.length && !filter.paths.includes(card.notePath)) return false;
    if (ids.size && !ids.has(card.id)) return false;
    if (notePath && card.notePath !== notePath) return false;
    if (folder && !(card.notePath === folder || card.notePath.startsWith(`${folder}/`))) return false;
    if (tag) {
      const noteTags = (tagMap.get(card.notePath) ?? []).map((item) => item.toLowerCase());
      if (!noteTags.includes(tag)) return false;
    }
    if (kinds.length > 0 && !kinds.includes(card.kind === "ai" ? "qa" : card.kind)) return false;
    if (filter.mode === "new") return card.schedulerPhase === "new";
    if (filter.mode === "wrong" || filter.mode === "weak") {
      return card.lapses > 0 || card.lastResult === "again" || (filter.mode === "weak" && card.lastResult === "hard");
    }
    return (filter.mode !== "due" && filter.mode !== "today") || card.dueAt <= now;
  });

  if (order === "random" || (filter.mode === "random" && filter.limit)) {
    for (let i = matched.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [matched[i], matched[j]] = [matched[j], matched[i]];
    }
    matched = matched.slice(0, filter.limit);
  }
  const phases = ["relearning", "learning", "review", "new"];
  if (order !== "random") matched.sort((a, b) => {
    const source = (a.notePath < b.notePath ? -1 : a.notePath > b.notePath ? 1 : 0)
      || a.position - b.position || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
    if (order === "difficulty") return b.difficulty - a.difficulty || source;
    if (order === "input") return ids.get(a.id)! - ids.get(b.id)!;
    if (order === "weak") return b.lapses - a.lapses || a.dueAt - b.dueAt || source;
    if (order === "due") return phases.indexOf(a.schedulerPhase) - phases.indexOf(b.schedulerPhase) || a.dueAt - b.dueAt || source;
    return source;
  });

  if ((filter.mode === "due" || filter.mode === "today") && filter.applyDailyLimits !== false) {
    let newTaken = 0;
    const limited = [];
    for (const card of matched) {
      if (reviewLimits.dailyReviewLimit > 0 && limited.length >= reviewLimits.dailyReviewLimit) break;
      const isNew = card.schedulerPhase === "new" && card.totalReviews === 0;
      if (isNew && reviewLimits.dailyNewLimit > 0 && newTaken >= reviewLimits.dailyNewLimit) continue;
      if (isNew) newTaken += 1;
      limited.push(card);
    }
    matched = limited;
  }

  return matched.slice(0, filter.limit).map(toReviewCard);
}

/** 返回演示用学习看板与近 84 天热力图。 */
export function getStudyDashboard(now: number): StudyDashboard {
  const all = [...cards.values()].filter((card) => card.status === "active");
  const base = studyStats(now);
  let newCount = 0;
  let learningCount = 0;
  let youngCount = 0;
  let matureCount = 0;
  let wrongCount = 0;
  for (const card of all) {
    if (card.schedulerPhase === "new") newCount += 1;
    else if (card.schedulerPhase === "learning" || card.schedulerPhase === "relearning") learningCount += 1;
    else if (card.intervalDays >= 21) matureCount += 1;
    else youngCount += 1;
    if (card.schedulerPhase === "relearning" || (card.totalReviews > 0 && card.intervalDays <= 1)) {
      wrongCount += 1;
    }
  }
  const heatmap: HeatmapDay[] = [];
  const todayMs = now * 1000;
  for (let offset = 83; offset >= 0; offset -= 1) {
    const d = new Date(todayMs - offset * 86_400_000);
    const yyyy = d.getFullYear();
    const mm = String(d.getMonth() + 1).padStart(2, "0");
    const dd = String(d.getDate()).padStart(2, "0");
    heatmap.push({ date: `${yyyy}-${mm}-${dd}`, count: offset === 0 ? 3 : offset % 5 === 0 ? 4 : 0 });
  }
  return {
    dueCount: base.dueCount,
    totalCards: base.totalCards,
    todayReviewed: 3,
    todayNewLearned: 1,
    streakDays: 1,
    newCount,
    learningCount,
    youngCount,
    matureCount,
    wrongCount,
    dailyNewLimit: reviewLimits.dailyNewLimit,
    dailyReviewLimit: reviewLimits.dailyReviewLimit,
    heatmap,
  };
}

/** 归一化听写答案：去首尾空白、转小写、压缩空白。 */
export function normalizeAnswer(value: string): string {
  return value.trim().toLowerCase().split(/\s+/).join(" ");
}

/** 听写判定（演示级：与答案/别名做精确归一化匹配）。 */
export function checkDictation(cardId: string, answer: string): DictationResult {
  const card = cards.get(cardId);
  if (!card || card.kind !== "vocabulary") {
    throw new Error("单词卡不存在");
  }
  const normalized = normalizeAnswer(answer);
  const candidates = [card.back, ...card.aliases].map(normalizeAnswer);
  return {
    correct: normalized.length > 0 && candidates.includes(normalized),
    expected: card.back,
    aliases: card.aliases,
  };
}

/** 提交复习评分并推进调度（演示级）。 */
export function submitReview(cardId: string, rating: string): ReturnType<typeof advanceCard> {
  const card = cards.get(cardId);
  if (!card) {
    throw new Error("卡片不存在");
  }
  return advanceCard(card, rating);
}

/** 撤回最近一次复习评分（演示级）。 */
export function undoLastReview(cardId: string): ReturnType<typeof advanceCard> {
  const card = cards.get(cardId);
  if (!card) {
    throw new Error("卡片不存在");
  }
  restoreSchedule(card);
  return {
    dueAt: card.dueAt,
    intervalDays: card.intervalDays,
    repetitions: 0,
    lapses: card.lapses,
    totalReviews: card.totalReviews,
    version: card.version,
    schedulerPhase: card.schedulerPhase,
    stability: card.intervalDays > 0 ? card.intervalDays : null,
    difficulty: card.difficulty,
  };
}

/** 调整最近一次复习评分（演示级）。 */
export function overrideLastReviewRating(cardId: string, rating: string): ReturnType<typeof advanceCard> {
  const card = cards.get(cardId);
  if (!card) {
    throw new Error("卡片不存在");
  }
  restoreSchedule(card);
  return advanceCard(card, rating);
}

/** 判定回答并在非纯练习模式下推进调度（演示级）。 */
export function evaluateAnswerCommand(cardId: string, answer: string, practice = false): ReturnType<typeof evaluateAnswer> & { progress: ReturnType<typeof advanceCard> | null } {
  const card = cards.get(cardId);
  if (!card) {
    throw new Error("卡片不存在");
  }
  const result = evaluateAnswer(card, answer);
  return { ...result, progress: practice ? null : advanceCard(card, result.isCorrect ? "good" : "again") };
}

/** 学习统计（演示级）。 */
export function getStudyStats(now: number) {
  return studyStats(now);
}

/** 拆卡草稿（演示级：返回写死的示例，不调用真实 AI）。 */
export function generateCards(input: { typeId: string; requestedCount: number }): GenerationResult {
  const kind = input.typeId === "vocabulary" ? "vocabulary" : input.typeId === "ai" ? "ai" : "qa";
  const drafts = demoDrafts(kind);
  const count = input.requestedCount > 0 ? Math.min(input.requestedCount, drafts.length) : drafts.length;
  return { cards: drafts.slice(0, count).map((draft) => ({ ...draft, draftId: crypto.randomUUID(), source: null })), warnings: ["浏览器演示使用固定示例草稿。"] };
}

/** 按类型生成演示拆卡草稿。 */
function demoDrafts(kind: string): Array<{ fields: Record<string, string> }> {
  if (kind === "vocabulary") {
    return [
      { fields: { front: "无处不在的；普遍存在的", back: "ubiquitous", detail: "/juːˈbɪkwɪtəs/", example: "Mobile devices have become ubiquitous in modern life.", rubric: "", source: "人类大脑对图像的记忆远强于抽象文字。" } },
      { fields: { front: "一丝不苟的；极其仔细的", back: "meticulous", detail: "/məˈtɪkjələs/", example: "The researcher kept meticulous records of every trial.", rubric: "", source: "刻意练习要求持续停留在学习区。" } },
      { fields: { front: "减轻；缓解", back: "alleviate", detail: "/əˈliːvieɪt/", example: "The policy may alleviate pressure on local hospitals.", rubric: "", source: "把知识画成结构图比做线性笔记更利于回忆。" } },
    ];
  }
  if (kind === "ai") {
    return [
      { fields: { front: "什么是费曼学习法？请用自己的话说明它的核心观点。", back: "费曼学习法要求用最简单的语言把一个概念讲给完全不懂的人听；讲不清楚，说明自己还没有真正理解。", detail: "来源：灵感随手记", example: "", rubric: "简单语言复述、讲不清楚 = 没理解、以教促学", source: "如果你不能把一个概念讲给一个完全不懂的人听，说明你自己还没有真正理解它。" } },
      { fields: { front: "刻意练习的两个必要条件是什么？", back: "任务难度略高于当前能力（学习区），并且能够获得即时反馈。", detail: "来源：灵感随手记", example: "", rubric: "难度略高于能力、即时反馈", source: "任务难度略高于当前能力，同时能获得即时反馈。" } },
    ];
  }
  return [
    { fields: { front: "费曼学习法的核心观点是什么？", back: "如果你不能把一个概念讲给一个完全不懂的人听，说明你自己还没有真正理解它。", detail: "来源：灵感随手记", example: "", rubric: "", source: "如果你不能把一个概念讲给一个完全不懂的人听，说明你自己还没有真正理解它。" } },
    { fields: { front: "为什么结构图比线性笔记更利于回忆？", back: "人类大脑对图像的记忆远强于抽象文字，结构图把知识组织成空间关系，回忆时有更多提取线索。", detail: "来源：灵感随手记", example: "", rubric: "", source: "人类大脑对图像的记忆远强于抽象文字。" } },
  ];
}
