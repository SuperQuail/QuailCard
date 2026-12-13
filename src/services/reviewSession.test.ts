import { beforeEach, describe, expect, test, vi } from "vitest";
import { createReviewSession, type ReviewSnapshot } from "./reviewSession";
import * as backend from "../api/backend";
import { getFilteredReviewQueue, getReviewQueue } from "./stores/reviewStore";
import type { ReviewCard } from "../domain/types";
vi.mock("../api/backend", () => ({
  submitReview: vi.fn(),
  evaluateAnswer: vi.fn(),
  undoLastReview: vi.fn(),
  overrideLastReviewRating: vi.fn(),
}));
vi.mock("./stores/reviewStore", () => ({
  getReviewQueue: vi.fn(),
  getFilteredReviewQueue: vi.fn(),
  refreshStats: vi.fn().mockResolvedValue(undefined),
}));
const card: ReviewCard = { id: "c1", notePath: "a.md", sourceRef: "", source: null, kind: "qa", front: "为什么？", back: "原理", detail: "", example: "", aliases: [], rubricPoints: [], state: "new", version: 1, revision: 17 };
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(getReviewQueue).mockResolvedValue([{ ...card }]);
  vi.mocked(backend.submitReview).mockResolvedValue({} as never);
  vi.mocked(backend.undoLastReview).mockResolvedValue({
    dueAt: 0, intervalDays: 0, repetitions: 0, lapses: 0, totalReviews: 0, version: 1, schedulerPhase: "new", stability: null, difficulty: 5,
  });
  vi.mocked(backend.overrideLastReviewRating).mockResolvedValue({
    dueAt: 86400, intervalDays: 1, repetitions: 0, lapses: 0, totalReviews: 1, version: 2, schedulerPhase: "learning", stability: null, difficulty: 5.5,
  });
});
describe("共享复习流程", () => {
  test("重开后重试保留首次耗时、答案、轮次和提交前的版本", async () => {
    const clock = vi.spyOn(performance, "now").mockReturnValue(100);
    try {
      const persist = vi.fn(async (_snapshot: ReviewSnapshot) => {});
      const flow = createReviewSession({ id: "retry", paths: [], includeAll: true, persist });
      await flow.loadQueue();
      await flow.restartRound();
      clock.mockReturnValue(700);
      vi.mocked(backend.submitReview).mockRejectedValueOnce(new Error("响应丢失"));
      await flow.rate("hard", "原答案", 650);
      const saved = persist.mock.calls[persist.mock.calls.length - 1][0];
      vi.mocked(getFilteredReviewQueue).mockResolvedValueOnce([{ ...card, version: 2, revision: 18, front: "新版" }]);
      const restored = createReviewSession({ id: "retry", paths: [], includeAll: true, saved });
      await restored.loadQueue();
      expect(restored.currentCard.value).toMatchObject({ front: card.front, revision: 17 });
      clock.mockReturnValue(2000);
      await restored.rate("good", "新答案");
      expect(backend.submitReview).toHaveBeenLastCalledWith("c1", "hard", 1, "retry:1:c1:1", 550, "原答案", 17);
      expect(restored.stats.hard).toBe(1);
    } finally { clock.mockRestore(); }
  });
  test("调度版本未变时 AI 重试仍绑定原题，冲突后刷新才采用新题", async () => {
    const saved: ReviewSnapshot = {
      queue: [card], index: 0, finished: false, stats: { again: 0, hard: 0, good: 0 }, completedIds: [],
      pendingAnswers: { c1: "原回答" }, pendingDurations: { c1: 300 },
    };
    const fresh = { ...card, revision: 18, front: "新版" };
    vi.mocked(getFilteredReviewQueue).mockResolvedValueOnce([fresh]).mockResolvedValueOnce([fresh]);
    vi.mocked(backend.evaluateAnswer).mockRejectedValueOnce({ code: "REVIEW_CONFLICT" });
    const flow = createReviewSession({ id: "pending", paths: [], includeAll: true, saved });
    await flow.loadQueue();
    await expect(flow.evaluate(card.id, "其他回答", 1)).rejects.toMatchObject({ code: "REVIEW_CONFLICT" });
    expect(backend.evaluateAnswer).toHaveBeenCalledWith("c1", "原回答", 1, "pending:0:c1:1", false, 300, 17);
    expect(flow.outcomes.value).toHaveLength(0);
    await flow.loadQueue(true);
    expect(flow.currentCard.value).toEqual(fresh);
  });
  test("读取和揭示不写调度，同次评分重试复用原身份及评分", async () => {
    const flow = createReviewSession({ id: "session", paths: [], includeAll: false });
    await flow.loadQueue(); await flow.nextCard();
    expect(backend.submitReview).not.toHaveBeenCalled();
    vi.mocked(backend.submitReview).mockRejectedValueOnce(new Error("网络中断"));
    await flow.rate("hard"); expect(flow.finished.value).toBe(false);
    await flow.rate("good");
    const calls = vi.mocked(backend.submitReview).mock.calls;
    expect(calls[0]).toEqual(["c1", "hard", 1, "session:0:c1:1", expect.any(Number), undefined, 17]);
    expect(calls[1]).toEqual(calls[0]);
    expect(flow.stats.hard).toBe(1); expect(flow.stats.good).toBe(0); expect(flow.finished.value).toBe(true);
    await flow.rate("good"); expect(backend.submitReview).toHaveBeenCalledTimes(2);
  });
  test("已提交但尚未翻页的历史恢复时跳过已完成卡片", async () => {
    vi.mocked(getFilteredReviewQueue).mockResolvedValueOnce([card]);
    const saved: ReviewSnapshot = { queue: [card], index: 0, finished: false, stats: { again: 0, hard: 0, good: 1 }, completedIds: [card.id] };
    const flow = createReviewSession({ id: "old", paths: [], includeAll: false, saved, persist: vi.fn().mockResolvedValue(undefined) });
    await flow.loadQueue();
    expect(flow.finished.value).toBe(true); expect(getReviewQueue).not.toHaveBeenCalled(); expect(backend.submitReview).not.toHaveBeenCalled();
  });
  test("多篇笔记队列去重，再来一轮重新获取版本", async () => {
    const flow = createReviewSession({ id: "multi", paths: ["a.md", "b.md"], includeAll: true });
    await flow.loadQueue(); expect(flow.queue.value).toHaveLength(1);
    expect(getReviewQueue).toHaveBeenCalledWith("a.md", true); expect(getReviewQueue).toHaveBeenCalledWith("b.md", true);
    await flow.rate("good");
    vi.mocked(getReviewQueue).mockResolvedValue([{ ...card, version: 2 }]); await flow.restartRound(); await flow.rate("good");
    expect(backend.submitReview).toHaveBeenLastCalledWith("c1", "good", 2, "multi:1:c1:2", expect.any(Number), undefined, 17);
  });
  test("自评换题时进度保存等待不计入下一题", async () => {
    const clock = vi.spyOn(performance, "now").mockReturnValue(100);
    try {
      vi.mocked(getReviewQueue).mockResolvedValueOnce([card, { ...card, id: "c2" }]);
      const flow = createReviewSession({ id: "timer", paths: [], includeAll: true,
        persist: async snapshot => { if (snapshot.index === 1) clock.mockReturnValue(900); },
      });
      await flow.loadQueue();
      clock.mockReturnValue(300);
      await flow.rate("good");
      clock.mockReturnValue(1050);
      await flow.rate("hard");
      expect(backend.submitReview).toHaveBeenLastCalledWith("c2", "hard", 1, "timer:0:c2:1", 150, undefined, 17);
    } finally { clock.mockRestore(); }
  });
  test("听写提交保留实际拼写与耗时，撤回后独立计时", async () => {
    const clock = vi.spyOn(performance, "now").mockReturnValue(100);
    try {
      const flow = createReviewSession({ id: "spell", paths: [], includeAll: false });
      await flow.loadQueue();
      clock.mockReturnValue(750);
      await flow.rate("again", "quailt", 650);
      expect(backend.submitReview).toHaveBeenLastCalledWith("c1", "again", 1, "spell:0:c1:1", 550, "quailt", 17);
      await flow.undoLast();
      clock.mockReturnValue(950);
      await flow.rate("good", "quail");
      expect(backend.submitReview).toHaveBeenLastCalledWith("c1", "good", 1, "spell:0:c1:1", 200, "quail", 17);
    } finally { clock.mockRestore(); }
  });
  test("AI 判定期间持有忙状态，重试保留最初作答并且只累计一次", async () => {
    const flow = createReviewSession({ id: "ai", paths: [], includeAll: false }); await flow.loadQueue();
    vi.mocked(backend.evaluateAnswer).mockRejectedValueOnce(new Error("网络错误")).mockResolvedValue({ isCorrect: false, feedback: "缺少要点", suggestedAnswer: "原理", missingPoints: [], progress: null });
    await expect(flow.evaluate(card.id, "第一次回答", 1)).rejects.toThrow("网络错误"); expect(flow.busy.value).toBe(false);
    await flow.evaluate(card.id, "改写回答", 1);
    expect(backend.evaluateAnswer).toHaveBeenLastCalledWith("c1", "第一次回答", 1, "ai:0:c1:1", false, expect.any(Number), 17);
    expect(vi.mocked(backend.evaluateAnswer).mock.calls[1]).toEqual(vi.mocked(backend.evaluateAnswer).mock.calls[0]);
    expect(flow.stats.again).toBe(1); expect(flow.outcomes.value[0].answer).toBe("第一次回答");
  });
  test("撤回上一张卡恢复统计、完成态与卡片版本，并允许重新评分", async () => {
    const flow = createReviewSession({ id: "undo", paths: [], includeAll: false });
    await flow.loadQueue();
    await flow.rate("good");
    expect(flow.finished.value).toBe(true);
    expect(flow.stats.good).toBe(1);
    expect(flow.canUndo.value).toBe(true);

    const undone = await flow.undoLast();
    expect(undone).toBe(true);
    expect(backend.undoLastReview).toHaveBeenCalledWith("c1", "undo:0:c1:1");
    expect(flow.finished.value).toBe(false);
    expect(flow.index.value).toBe(0);
    expect(flow.stats.good).toBe(0);
    expect(flow.canUndo.value).toBe(false);

    await flow.rate("hard");
    expect(flow.stats.hard).toBe(1);
    expect(flow.finished.value).toBe(true);
  });
  test("AI 判定后协同改档同步修正本轮统计与结果", async () => {
    const flow = createReviewSession({ id: "override", paths: [], includeAll: false });
    await flow.loadQueue();
    vi.mocked(backend.evaluateAnswer).mockResolvedValue({
      isCorrect: false,
      feedback: "缺少边界条件",
      suggestedAnswer: "原理",
      missingPoints: ["边界条件"],
      progress: null,
    });
    await flow.evaluate(card.id, "只答了主流程", 1);
    expect(flow.stats.again).toBe(1);

    await flow.overrideLastRating("hard");
    expect(backend.overrideLastReviewRating).toHaveBeenCalledWith("c1", "override:0:c1:1", "hard");
    expect(flow.stats.again).toBe(0);
    expect(flow.stats.hard).toBe(1);
    expect(flow.outcomes.value[0].rating).toBe("hard");
  });
  test("现场编辑卡片后热更新队列字段而不破坏版本", async () => {
    const flow = createReviewSession({ id: "edit", paths: [], includeAll: false });
    await flow.loadQueue();
    flow.replaceCard({
      id: "c1", notePath: "a.md", sourceRef: "sec", source: null, kind: "qa",
      front: "新问题", back: "新答案", detail: "来源", example: "", aliases: [], rubricPoints: ["要点一"],
      position: 0, revision: 18, schedulerPhase: "new", dueAt: 0, intervalDays: 0, totalReviews: 0, version: 1,
    });
    expect(flow.currentCard.value?.front).toBe("新问题");
    expect(flow.currentCard.value?.rubricPoints).toEqual(["要点一"]);
    await flow.rate("hard", "新的回答");
    expect(backend.submitReview).toHaveBeenCalledWith("c1", "hard", 1, "edit:0:c1:1", expect.any(Number), "新的回答", 18);
  });
  test("组卷筛选与纯练习模式：走过滤队列接口，AI 判定带 practice 标记且不写排期", async () => {
    vi.mocked(getFilteredReviewQueue).mockResolvedValue([{ ...card }]);
    vi.mocked(backend.evaluateAnswer).mockResolvedValue({
      isCorrect: true,
      feedback: "回答完整",
      suggestedAnswer: "原理",
      missingPoints: [],
      progress: null,
    });
    const flow = createReviewSession({
      id: "cram",
      paths: [],
      includeAll: false,
      filter: { mode: "cram", folder: "Java面试", kinds: ["qa"] },
      practiceOnly: true,
    });
    await flow.loadQueue();
    expect(getFilteredReviewQueue).toHaveBeenCalledWith({ mode: "cram", folder: "Java面试", kinds: ["qa"] });
    await flow.evaluate(card.id, "完整原理", 1);
    expect(backend.evaluateAnswer).toHaveBeenCalledWith("c1", "完整原理", 1, "cram:0:c1:1", true, undefined, 17);
    await flow.overrideLastRating("hard");
    expect(backend.overrideLastReviewRating).not.toHaveBeenCalled();
    expect(flow.stats.hard).toBe(1);
    await flow.undoLast();
    expect(backend.undoLastReview).not.toHaveBeenCalled();
    expect(flow.stats.hard).toBe(0);
  });
});
