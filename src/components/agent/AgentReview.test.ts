import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, h, shallowRef } from "vue";
import { beforeEach, expect, test, vi } from "vitest";
import type { AgentMessage } from "../../domain/agent";
import type { ReviewCard } from "../../domain/types";
import { agentReviewFlow, clearAgentReviews } from "../../services/agentReview";
import { getFilteredReviewQueue } from "../../services/stores/reviewStore";
import { submitReview } from "../../api/backend";
import { saveReview } from "../../api/agent";
import AgentReview from "./AgentReview.vue";

vi.mock("../../services/stores/reviewStore", () => ({ getFilteredReviewQueue: vi.fn() }));
vi.mock("../../api/backend", () => ({ submitReview: vi.fn() }));
vi.mock("../../api/agent", () => ({ saveReview: vi.fn() }));
const card = { id: "one", notePath: "a.md", front: "新题", version: 3 } as ReviewCard;
const message: AgentMessage = { id: "m", kind: "review", role: "assistant", content: "", data: {
  mode: "cards", paths: ["a.md", "b.md"], cardIds: ["one", "two"], order: "input", limit: 2, practiceOnly: true,
} };

beforeEach(() => {
  clearAgentReviews();
  vi.clearAllMocks();
  vi.mocked(getFilteredReviewQueue).mockResolvedValue([card]);
});

test.each(["default", "difficulty"])("Agent 将 %s 排序传入真实队列接口，恢复沿用原顺序", async order => {
  const flow = agentReviewFlow("s", { ...message, data: { ...message.data, order } }, ["a.md"]);
  await flow.loadQueue();
  expect(getFilteredReviewQueue).toHaveBeenCalledWith(expect.objectContaining({ order, paths: ["a.md"] }));
  await flow.loadQueue(true);
  expect(getFilteredReviewQueue).toHaveBeenLastCalledWith(expect.objectContaining({ order: "input", cardIds: ["one"] }));
});

test("指定卡片仅练习不写排期或正式进度，切换到无交集范围立即隐藏原题", async () => {
  const flow = agentReviewFlow("s", message, ["a.md"]);
  // 测试工具会把带 ref 的初始 props 独立保存并覆盖 setProps。让父组件像工作区一样切换 flow。
  const selected = shallowRef(flow);
  const parent = defineComponent(() => () => h(AgentReview, { flow: selected.value, aiGrading: false, studyEnabled: true }));
  const wrapper = mount(parent, { global: { stubs: { ReviewCardHost: true } } });
  await flushPromises();
  expect(getFilteredReviewQueue).toHaveBeenCalledWith({ mode: "cards", paths: ["a.md"], cardIds: ["one", "two"], order: "input", limit: 2 });
  expect(wrapper.text()).toContain("仅练习");
  await flow.rate("hard");
  expect(submitReview).not.toHaveBeenCalled();
  expect(saveReview).not.toHaveBeenCalled();
  expect(wrapper.text()).not.toContain("生成学习笔记");
  const blocked = agentReviewFlow("s", message, ["c.md"]);
  selected.value = blocked;
  await flushPromises();
  expect(wrapper.getComponent(AgentReview).props("flow")).toBe(blocked);
  expect(blocked.queue.value).toEqual([]);
  expect(wrapper.text()).toContain("当前引用范围内没有");
  expect(getFilteredReviewQueue).toHaveBeenCalledTimes(1);
  expect(wrapper.text()).not.toContain("回顾薄弱点");
});

test("历史题干、范围外答案和失效卡片不进入恢复后的队列与摘要", async () => {
  const progress = {
    queue: [{ ...card, front: "旧题" }, { ...card, id: "two", notePath: "b.md" }, { ...card, id: "gone" }],
    completedIds: ["two"], stats: { good: 0, again: 1, hard: 0 }, index: 1, finished: true,
    pendingAnswers: { two: "越界答案" }, outcomes: [{ question: "越界题", answer: "越界答案", notePath: "b.md", rating: "again" }],
    historyStack: [{ index: 1, cardId: "two", rating: "again", idempotencyKey: "k" }],
  };
  const flow = agentReviewFlow("s", { ...message, data: { mode: "random", paths: [], progress } }, ["a.md"]);
  expect(flow.currentCard.value).toBeNull();
  expect(flow.outcomes.value).toEqual([]);
  await flow.loadQueue();
  expect(getFilteredReviewQueue).toHaveBeenCalledWith(expect.objectContaining({ paths: ["a.md"], cardIds: ["one", "gone"] }));
  expect(flow.queue.value).toEqual([card]);
  expect(flow.stats.again).toBe(0);
  expect(JSON.stringify(vi.mocked(saveReview).mock.calls)).not.toContain("越界");
  vi.mocked(getFilteredReviewQueue).mockResolvedValueOnce([]);
  await flow.loadQueue(true);
  expect(flow.queue.value).toEqual([]);
});
