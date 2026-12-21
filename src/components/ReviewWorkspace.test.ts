import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { ref } from "vue";
import ReviewWorkspace from "./ReviewWorkspace.vue";
import * as backend from "../api/backend";
import { saveCard } from "../services/stores/cardStore";
import {
  aiGradingEnabled,
  getFilteredReviewQueue,
  getReviewQueue,
  getStudyDashboard,
  setVocabReviewMode,
  vocabReviewMode,
  voiceSettings,
} from "../services/stores/reviewStore";
import type { ReviewCard, StudyDashboard } from "../domain/types";

vi.mock("../api/backend", () => ({
  submitReview: vi.fn(),
  evaluateAnswer: vi.fn(),
  undoLastReview: vi.fn(),
  overrideLastReviewRating: vi.fn(),
  readNote: vi.fn(),
  lookupDictionaryWord: vi.fn(),
  transcribeVoice: vi.fn(),
  synthesizeInterviewSpeech: vi.fn(),
  interviewFollowUp: vi.fn(),
}));
vi.mock("../services/stores/cardStore", () => ({
  saveCard: vi.fn(),
}));
vi.mock("../services/stores/reviewStore", () => {
  const mode = ref<"dictation" | "recognition">("dictation");
  return {
    aiGradingEnabled: ref(false),
    vocabReviewMode: mode,
    voiceSettings: ref({
      asrEngine: "deepseek",
      asrProviderId: null,
      autoSubmitAfterVoice: false,
      ttsEnabled: false,
    }),
    setVocabReviewMode: vi.fn(async (next: "dictation" | "recognition") => { mode.value = next; }),
    getReviewQueue: vi.fn(),
    getFilteredReviewQueue: vi.fn(),
    getStudyDashboard: vi.fn(),
    refreshStats: vi.fn(),
    evaluateAnswer: vi.fn(),
    checkDictation: vi.fn(),
    synthesizeSpeech: vi.fn(),
  };
});

const card: ReviewCard = {
  id: "one",
  notePath: "a.md",
  sourceRef: "核心原理",
  source: { from: 4, to: 8, excerpt: "核心原理", prefix: "前文：\n", suffix: "\n后文" },
  kind: "qa",
  front: "问题",
  back: "参考内容\n\n```ts\nconst x = 1;\n```",
  detail: "",
  example: "",
  aliases: [],
  rubricPoints: ["要点A", "要点B"],
  state: "new",
  version: 1,
};

const sampleDashboard: StudyDashboard = {
  dueCount: 12,
  totalCards: 40,
  todayReviewed: 8,
  todayNewLearned: 3,
  streakDays: 5,
  newCount: 10,
  learningCount: 5,
  youngCount: 15,
  matureCount: 10,
  wrongCount: 4,
  dailyNewLimit: 25,
  dailyReviewLimit: 150,
  heatmap: [
    { date: "2026-11-24", count: 6 },
    { date: "2026-11-25", count: 8 },
  ],
};

let wrapper: ReturnType<typeof mount>;

beforeEach(() => {
  vi.clearAllMocks();
  aiGradingEnabled.value = false;
  vocabReviewMode.value = "dictation";
  voiceSettings.value = {
    asrEngine: "deepseek",
    asrProviderId: null,
    autoSubmitAfterVoice: false,
    ttsEnabled: false,
  };
  vi.mocked(backend.lookupDictionaryWord).mockResolvedValue(null);
  vi.mocked(backend.synthesizeInterviewSpeech).mockResolvedValue("data:audio/mpeg;base64,AAAA");
  vi.mocked(backend.interviewFollowUp).mockResolvedValue({
    mode: "question",
    followUpQuestion: "并发写入场景下会出现什么风险？",
    focusPoint: "并发安全",
    feedback: "",
    isSolid: null,
    suggestedAnswer: "",
  });
  vi.mocked(getReviewQueue).mockResolvedValue([{ ...card }, { ...card, id: "two", front: "第二题" }]);
  vi.mocked(getFilteredReviewQueue).mockResolvedValue([{ ...card }]);
  vi.mocked(getStudyDashboard).mockResolvedValue(sampleDashboard);
  vi.mocked(backend.submitReview).mockResolvedValue({} as never);
  vi.mocked(backend.undoLastReview).mockResolvedValue({
    dueAt: 0, intervalDays: 0, repetitions: 0, lapses: 0, totalReviews: 0, version: 1, schedulerPhase: "new", stability: null, difficulty: 5,
  });
  vi.mocked(backend.overrideLastReviewRating).mockResolvedValue({
    dueAt: 86400, intervalDays: 1, repetitions: 0, lapses: 0, totalReviews: 1, version: 2, schedulerPhase: "learning", stability: null, difficulty: 5.5,
  });
  vi.mocked(backend.readNote).mockResolvedValue({ path: "a.md", title: "a", content: "前文：\n核心原理\n后文", mtime: 1 });
});
afterEach(() => wrapper?.unmount());

/** 模拟键盘事件，测试快捷键与暂停状态。 */
async function key(value: string, init: KeyboardEventInit = {}): Promise<void> {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: value, ...init }));
  await flushPromises();
}

/** 等待旧卡 300ms 滑走动画结束；完成页只会在旧卡离开后出现。 */
async function settleLeaving(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 350));
  await flushPromises();
}

describe("复习工作区", () => {
  test("切走保留答案和队列，暂停评分快捷键，返回继续原进度", async () => {
    wrapper = mount(ReviewWorkspace, { props: { title: "今日复习", notePath: null, includeAll: false } });
    await flushPromises();
    expect(wrapper.element.tagName).toBe("MAIN");
    expect(wrapper.classes()).not.toContain("fixed");
    await key(" ");
    expect(wrapper.text()).toContain("参考内容");
    expect(wrapper.find("pre").text()).toContain("const x = 1;");
    await wrapper.setProps({ suspended: true });
    await key("3");
    await key("Escape");
    expect(backend.submitReview).not.toHaveBeenCalled();
    expect(wrapper.emitted("close")).toBeUndefined();
    await wrapper.setProps({ suspended: false });
    expect(wrapper.text()).toContain("参考内容");
    await key("3");
    expect(backend.submitReview).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("第二题");
    expect(getReviewQueue).toHaveBeenCalledTimes(1);
  });

  test("听写卡揭示前显示挖空例句并支持 Tab 渐进提示，切走时暂停空格提交", async () => {
    vi.mocked(getReviewQueue).mockResolvedValue([{
      ...card,
      kind: "vocabulary",
      front: "放弃",
      back: "abandon",
      example: "He decided to abandon the sinking ship.",
    }]);
    wrapper = mount(ReviewWorkspace, { props: { title: "听写", notePath: "a.md", includeAll: true } });
    await flushPromises();
    expect(wrapper.text()).toContain("He decided to");
    expect(wrapper.text()).not.toContain("abandon");
    await key("Tab");
    expect(wrapper.text()).toContain("a _ _ _ _ _ n  (7)");

    await wrapper.get("input").setValue("draft");
    await wrapper.setProps({ suspended: true });
    await key(" ");
    await wrapper.setProps({ suspended: false });
    expect((wrapper.get("input").element as HTMLInputElement).value).toBe("draft");
    expect(wrapper.text()).not.toContain("正确答案");
  });

  test("AI 判定展示遗漏与命中要点，并允许按 2 协同调整档位", async () => {
    aiGradingEnabled.value = true;
    vi.mocked(backend.evaluateAnswer).mockResolvedValue({
      isCorrect: false,
      feedback: "方向正确但漏掉要点B",
      missingPoints: ["要点B"],
      suggestedAnswer: "完整答案",
      progress: null,
    });
    wrapper = mount(ReviewWorkspace, { props: { title: "AI 复习", notePath: null, includeAll: false } });
    await flushPromises();
    await wrapper.get("textarea").setValue("只答了要点A");
    await wrapper.get("button.primary-btn").trigger("click");
    await flushPromises();

    expect(wrapper.text()).toContain("遗漏要点（1）");
    expect(wrapper.text()).toContain("要点B");
    expect(wrapper.text()).toContain("已命中要点（1）");
    expect(wrapper.text()).toContain("要点A");
    expect(wrapper.text()).toContain("推荐");

    const toggleBtn = wrapper.findAll("button").find((btn) => btn.text().includes("收起"));
    expect(toggleBtn).toBeDefined();
    await toggleBtn!.trigger("click");
    expect(wrapper.text()).not.toContain("完整答案");
    expect(wrapper.text()).toContain("展开");
    await toggleBtn!.trigger("click");
    expect(wrapper.text()).toContain("完整答案");

    await key("2");
    expect(backend.overrideLastReviewRating).toHaveBeenCalledWith("one", expect.any(String), "hard");
    expect(wrapper.text()).toContain("第二题");
  });

  test("支持 O 打开原文抽屉高亮来源、Esc 逐层关闭、E 现场改卡与 Ctrl+Z 撤回", async () => {
    vi.mocked(saveCard).mockResolvedValue({
      ...card,
      front: "修改后的问题",
      back: "修改后的答案",
      position: 0,
      schedulerPhase: "new",
      dueAt: 0,
      intervalDays: 0,
      totalReviews: 0,
    });
    wrapper = mount(ReviewWorkspace, { props: { title: "今日复习", notePath: null, includeAll: false } });
    await flushPromises();

    await key("o");
    expect(backend.readNote).toHaveBeenCalledWith("a.md");
    expect(wrapper.find("aside[aria-label='原文上下文'] mark").text()).toBe("核心原理");
    await key("Escape");
    expect(wrapper.find("aside[aria-label='原文上下文']").exists()).toBe(false);
    expect(wrapper.emitted("close")).toBeUndefined();

    await key("e");
    expect(wrapper.text()).toContain("编辑卡片");
    const areas = wrapper.findAll("textarea");
    await areas[0].setValue("修改后的问题");
    await areas[1].setValue("修改后的答案");
    await wrapper.findAll("button").find((btn) => btn.text().includes("保存修改"))?.trigger("click");
    await flushPromises();
    expect(saveCard).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("修改后的问题");

    await key(" ");
    await key("3");
    expect(wrapper.text()).toContain("第二题");
    await key("z", { ctrlKey: true });
    expect(backend.undoLastReview).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("修改后的问题");
  });

  test("单词卡支持顶栏一键切换听写与认词模式，认词卡空格翻面并自评", async () => {
    vi.mocked(getReviewQueue).mockResolvedValue([{
      ...card,
      kind: "vocabulary",
      front: "短暂的；转瞬即逝的",
      back: "ephemeral",
      detail: "/ɪˈfemərəl/",
      example: "Fame is often ephemeral.",
    }]);
    vi.mocked(backend.lookupDictionaryWord).mockResolvedValue({
      word: "ephemeral", phonetic: "ɪˈfemərəl", translation: "a. 短暂的",
      definition: null, pos: null, collins: 3, oxford: 1, bnc: null, frq: 14116, exchange: "r:more ephemeral",
    });
    wrapper = mount(ReviewWorkspace, { props: { title: "背词", notePath: "a.qword", includeAll: true } });
    await flushPromises();

    expect(wrapper.text()).toContain("听写");
    const recognitionBtn = wrapper.findAll('[role="group"][aria-label="单词复习模式"] button').find((b) => b.text() === "认词");
    expect(recognitionBtn).toBeDefined();
    await recognitionBtn!.trigger("click");
    await flushPromises();
    expect(setVocabReviewMode).toHaveBeenCalledWith("recognition");

    expect(wrapper.text()).toContain("ephemeral");
    expect(wrapper.text()).not.toContain("短暂的；转瞬即逝的");
    await key(" ");
    expect(wrapper.text()).toContain("短暂的；转瞬即逝的");
    expect(wrapper.text()).toContain("牛津 3000");

    await key("3");
    expect(backend.submitReview).toHaveBeenCalledTimes(1);
  });

  test("填空卡支持单空点击揭晓与空格全揭晓后自评", async () => {
    vi.mocked(getReviewQueue).mockResolvedValue([{
      ...card,
      notePath: "net.qdeck",
      kind: "cloze",
      front: "TCP 通过 {{c1::三次握手::建立}} 建链，通过 {{c2::四次挥手}} 断开。",
      back: "全双工连接需要双向关闭。",
    }]);
    wrapper = mount(ReviewWorkspace, { props: { title: "网络填空", notePath: "net.qdeck", includeAll: true } });
    await flushPromises();

    // 独立卡组不允许绕过 .qdeck 直接弹窗编辑
    expect(wrapper.find('button[aria-label="编辑当前卡片"]').exists()).toBe(false);
    expect(wrapper.text()).toContain("[建立]");
    expect(wrapper.text()).not.toContain("三次握手");
    expect(wrapper.text()).not.toContain("全双工连接需要双向关闭");

    // 点击第一个空只揭晓第一个空
    await wrapper.get('button[aria-label="揭晓填空（提示：建立）"]').trigger("click");
    expect(wrapper.text()).toContain("三次握手");
    expect(wrapper.text()).not.toContain("四次挥手");

    // 按空格揭晓其余空并露出补充解析与评分行
    await key(" ");
    expect(wrapper.text()).toContain("四次挥手");
    expect(wrapper.text()).toContain("全双工连接需要双向关闭");
    await key("3");
    expect(backend.submitReview).toHaveBeenCalledTimes(1);
  });

  test("启动页展示学习看板与热力图，并支持按目录与考前突击组卷", async () => {
    wrapper = mount(ReviewWorkspace, {
      props: {
        title: "复习中心",
        notePath: null,
        includeAll: false,
        launcher: true,
        folderNames: ["Java面试", "考研英语"],
        notes: [
          { path: "Java面试/高频.qdeck", title: "高频", tagsJson: JSON.stringify(["JVM", "并发"]), aliases: [], cardCount: 10, dueCount: 2, mtime: 1 },
        ],
      },
    });
    await flushPromises();

    expect(getStudyDashboard).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("连续打卡");
    expect(wrapper.text()).toContain("近 12 周");
    expect(wrapper.text()).toContain("今日到期");
    expect(wrapper.findAll(".deck-under")).toHaveLength(0);

    // 组卷默认折叠在最后一页，点开后才能切换模式与筛选
    expect(wrapper.find('select[aria-label="按目录筛选"]').exists()).toBe(false);
    const composeToggle = wrapper.findAll("button").find((b) => b.text().includes("自定义组卷"));
    expect(composeToggle).toBeDefined();
    expect(composeToggle!.attributes("aria-expanded")).toBe("false");
    await composeToggle!.trigger("click");
    expect(composeToggle!.attributes("aria-expanded")).toBe("true");

    // 切换考前突击并选择目录与题型
    const cramBtn = wrapper.findAll('[role="radio"]').find((b) => b.text().includes("考前突击"));
    await cramBtn!.trigger("click");
    await wrapper.get('select[aria-label="按目录筛选"]').setValue("Java面试");
    const clozeChip = wrapper.findAll("button").find((b) => b.text() === "填空");
    await clozeChip!.trigger("click");
    await wrapper.get('section[aria-label="自定义组卷复习"] button.primary-btn').trigger("click");

    const emitted = wrapper.emitted("start-filtered");
    expect(emitted).toBeTruthy();
    expect(emitted![0][0]).toEqual({
      title: "考前突击 · Java面试",
      filter: {
        mode: "cram",
        order: "default",
        folder: "Java面试",
        tag: null,
        kinds: ["cloze"],
        applyDailyLimits: false,
      },
      practiceOnly: true,
    });
  });

  test("纯练习模式不改写后端排期且支持本轮撤回", async () => {
    vi.mocked(getFilteredReviewQueue).mockResolvedValue([{ ...card }]);
    wrapper = mount(ReviewWorkspace, {
      props: {
        title: "考前突击",
        notePath: null,
        includeAll: false,
        filter: { mode: "cram", folder: "Java面试" },
        practiceOnly: true,
      },
    });
    await flushPromises();

    expect(getFilteredReviewQueue).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("仅练习 · 不改排期");
    await key(" ");
    await key("3");
    expect(backend.submitReview).not.toHaveBeenCalled();
    expect(wrapper.find(".deck-card--leaving-good").exists()).toBe(true);
    await settleLeaving();
    expect(wrapper.text()).toContain("本轮复习完成");
    expect(wrapper.text()).toContain("纯练习模式，未修改排期");

    await key("z", { ctrlKey: true });
    expect(backend.undoLastReview).not.toHaveBeenCalled();
    expect(wrapper.text()).toContain("问题");
  });

  test("AI 问答卡支持面试官追问一层与语音读题，且追问不改写排期", async () => {
    aiGradingEnabled.value = true;
    voiceSettings.value = {
      asrEngine: "deepseek",
      asrProviderId: null,
      autoSubmitAfterVoice: false,
      ttsEnabled: true,
    };
    vi.mocked(backend.evaluateAnswer).mockResolvedValue({
      isCorrect: true,
      feedback: "核心概念准确",
      missingPoints: [],
      suggestedAnswer: "标准答案",
      progress: null,
    });
    vi.mocked(backend.interviewFollowUp)
      .mockResolvedValueOnce({
        mode: "question",
        followUpQuestion: "如果出现哈希冲突极端退化怎么优化？",
        focusPoint: "底层原理",
        feedback: "",
        isSolid: null,
        suggestedAnswer: "",
      })
      .mockResolvedValueOnce({
        mode: "feedback",
        followUpQuestion: "",
        focusPoint: "",
        feedback: "红黑树转换阈值答得非常准确。",
        isSolid: true,
        suggestedAnswer: "链表长度超过 8 且数组容量 >= 64 时转红黑树。",
      });

    wrapper = mount(ReviewWorkspace, { props: { title: "AI 面试", notePath: null, includeAll: false } });
    await flushPromises();

    // 读题按钮可见（受 voiceSettings.ttsEnabled 控制）
    expect(wrapper.find('button[aria-label="语音读题"]').exists()).toBe(true);
    expect(wrapper.find('button[aria-label="语音口述作答"]').exists()).toBe(true);

    // 提交初始回答进入判定结果
    await wrapper.get("textarea").setValue("我的回答");
    await wrapper.get("button.primary-btn").trigger("click");
    await flushPromises();

    // 按 F 触发追问一层
    await key("f");
    expect(backend.interviewFollowUp).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("如果出现哈希冲突极端退化怎么优化？");
    expect(wrapper.text()).toContain("底层原理");

    // 追问激活期间按空格不误跳下一题
    await key(" ");
    expect(wrapper.text()).toContain("如果出现哈希冲突极端退化怎么优化？");

    // 回应追问并获得面试官点评
    const areas = wrapper.findAll("textarea");
    await areas[areas.length - 1].setValue("链表转红黑树");
    const submitFuBtn = wrapper.findAll("button").find((b) => b.text().includes("提交追问回答"));
    expect(submitFuBtn).toBeDefined();
    await submitFuBtn!.trigger("click");
    await flushPromises();

    expect(backend.interviewFollowUp).toHaveBeenCalledTimes(2);
    expect(wrapper.text()).toContain("红黑树转换阈值答得非常准确");
    expect(wrapper.text()).toContain("再追问一层");
    expect(backend.submitReview).not.toHaveBeenCalled();
  });

  test("卡片叠按真实剩余露出最多 3 张边，页眉显示题型、来源与序号", async () => {
    vi.mocked(getReviewQueue).mockResolvedValue(Array.from({ length: 5 }, (_, i) => ({
      ...card,
      id: `card-${i + 1}`,
      front: `问题 ${i + 1}`,
      back: `答案 ${i + 1}`,
      sourceRef: `来源 ${i + 1}`,
    })));
    wrapper = mount(ReviewWorkspace, { props: { title: "今日复习", notePath: null, includeAll: false } });
    await flushPromises();

    expect(wrapper.text()).toContain("还剩 4 张");
    expect(wrapper.findAll(".deck-under")).toHaveLength(3);
    const firstHead = wrapper.get(".deck-card header").text();
    expect(firstHead).toContain("问答");
    expect(firstHead).toContain("来源 1");
    expect(firstHead).toContain("01");

    await key(" ");
    await key("3");
    expect(wrapper.text()).toContain("还剩 3 张");
    expect(wrapper.findAll(".deck-under")).toHaveLength(3);
    expect(wrapper.findAll(".deck-card")).toHaveLength(2);
    expect(wrapper.get(".deck-card header").text()).toContain("02");
    expect(wrapper.get(".deck-card header").text()).toContain("来源 2");
  });

  test.each([
    ["1", "again"],
    ["2", "hard"],
    ["3", "good"],
  ])("评分 %s 后旧卡按 %s 方向滑走、保留揭晓状态且不再响应键盘", async (num, direction) => {
    vi.mocked(getReviewQueue).mockResolvedValue([
      { ...card, id: "one", front: "第一题", back: "第一题答案" },
      { ...card, id: "two", front: "第二题", back: "第二题答案" },
    ]);
    wrapper = mount(ReviewWorkspace, { props: { title: "今日复习", notePath: null, includeAll: false } });
    await flushPromises();

    await key(" ");
    expect(wrapper.text()).toContain("第一题答案");
    await key(num);
    const leavingCard = wrapper.get(`.deck-card--leaving-${direction}`);
    expect(leavingCard.text()).toContain("第一题答案");
    expect(wrapper.text()).toContain("第二题");
    expect(wrapper.findAll(".deck-card")).toHaveLength(2);

    // 旧卡被 suspended 冻结键盘；新卡还未揭晓，重复按评分键不能再次提交。
    await key(num);
    expect(backend.submitReview).toHaveBeenCalledTimes(1);

    await settleLeaving();
    expect(wrapper.find(".deck-card--leaving").exists()).toBe(false);
    expect(wrapper.findAll(".deck-card")).toHaveLength(1);
  });

  test("prefers-reduced-motion 时评分后不保留滑走的旧卡", async () => {
    vi.stubGlobal("matchMedia", vi.fn().mockReturnValue({ matches: true }));
    try {
      wrapper = mount(ReviewWorkspace, { props: { title: "今日复习", notePath: null, includeAll: false } });
      await flushPromises();
      await key(" ");
      await key("3");
      expect(wrapper.find(".deck-card--leaving").exists()).toBe(false);
      expect(wrapper.text()).toContain("第二题");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
