import { afterEach, describe, expect, test, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { nextTick } from "vue";
import AgentContextGauge from "./AgentContextGauge.vue";
import AgentMemoryPanel from "./AgentMemoryPanel.vue";
import AgentRecentStudy from "./AgentRecentStudy.vue";
import type { AgentContextUsage } from "../../domain/agentContext";
import type { AgentStudyFlow } from "../../composables/useAgentStudy";
import type { LearningRecord } from "../../domain/agentLearning";
import type { ProviderSummary } from "../../domain/types";

enableAutoUnmount(afterEach);
const provider = { id: "p", model: "test", models: [] } as unknown as ProviderSummary;
const usage: AgentContextUsage = {
  providerId: "p", model: "test", inputTokens: 3200, contextWindow: 10000, estimated: false,
  systemTokens: 400, memoryTokens: 200, historyTokens: 1500, toolTokens: 1100,
  reservedOutputTokens: 2000, cacheReadTokens: 3000, cacheWriteTokens: null,
  totalInputTokens: 15000, totalOutputTokens: 4500, totalEstimated: false, compression: null,
};
const review: LearningRecord = {
  id: "r", sessionId: "old", subject: "语法", topic: "过去完成时", status: "needsPractice", kind: "review",
  createdAt: 1000, updatedAt: 1000, relatedNotes: ["英语.md"], sourceMessageIds: ["m"],
  generatedNote: "学习笔记/语法.md", corrections: [], covered: [], evidence: [], difficulties: ["过去式"], nextSteps: [],
  reviewResults: { total: 3, remembered: 1, hard: 1, forgot: 1, remaining: 2 },
};
/** 只模拟学习操作，验证控件不直接修改传入资料。 */
function studyFlow() {
  return {
    state: { learning: { enabled: true, trackWords: false, records: [review] }, learningError: "" },
    refresh: vi.fn(), settings: vi.fn(), update: vi.fn().mockResolvedValue(true), remove: vi.fn().mockResolvedValue(true),
  } as unknown as AgentStudyFlow;
}

describe("输入框上下文用量", () => {
  test("按钮只显示圆环和用量，未请求时没有虚构占比，键盘仍可查看详情", async () => {
    const wrapper = mount(AgentContextGauge, { props: { provider, canCompact: false } });
    const trigger = wrapper.get('button[aria-label="上下文窗口"]');
    expect(trigger.text()).toBe("");
    expect(trigger.findAll("circle")).toHaveLength(1);
    expect(trigger.get("svg").find("path").exists()).toBe(false);
    await wrapper.setProps({ usage });
    expect(trigger.text()).toBe("32%");
    expect(trigger.get("circle[stroke-dasharray]").attributes("stroke-dasharray")).toBe("32 100");
    await trigger.trigger("keydown", { key: "ArrowDown" });
    expect(trigger.attributes("aria-expanded")).toBe("true");
    expect(document.querySelector('[aria-label="上下文用量详情"]')?.textContent).toContain("3,200 / 10,000");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await nextTick();
    expect(trigger.attributes("aria-expanded")).toBe("false");
  });
  test("本次输入含命中缓存，与历史累加、输出预留分列，手动压缩不发送聊天", async () => {
    const wrapper = mount(AgentContextGauge, { props: { usage, provider, canCompact: true } });
    expect(wrapper.text()).toContain("32%");
    await wrapper.get("button").trigger("click");
    const details = document.querySelector('[aria-label="上下文用量详情"]')!;
    expect(details.textContent).toContain("3,200 / 10,000");
    expect(details.textContent).toContain("本次缓存命中3,000");
    expect(details.textContent).toContain("本次缓存写入暂无数据");
    expect(details.textContent).toContain("15,000 / 4,500");
    details.querySelector<HTMLButtonElement>(".ghost-btn")!.click();
    expect(wrapper.emitted("compact")).toHaveLength(1);
    await nextTick();
    expect(document.body.contains(details)).toBe(false);
  });
  test("未配置容量不编造百分比，模型切换后隐藏旧用量", async () => {
    const wrapper = mount(AgentContextGauge, { props: { usage: { ...usage, contextWindow: null, estimated: true }, provider, canCompact: false } });
    expect(wrapper.text()).toContain("≈3,200");
    expect(wrapper.text()).not.toContain("%");
    await wrapper.get("button").trigger("mouseenter");
    expect(document.body.textContent).toContain("模型设置");
    await wrapper.setProps({ provider: { ...provider, model: "other" } });
    expect(document.body.textContent).not.toContain("3,200");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await nextTick();
    expect(wrapper.get("button").attributes("aria-expanded")).toBe("false");
  });
  test("临界值按实际占用提示风险，低于百分之一仍有可读数值", async () => {
    const wrapper = mount(AgentContextGauge, { props: { usage: { ...usage, inputTokens: 1 }, provider, canCompact: false } });
    expect(wrapper.text()).toContain("<1%");
    for (const [inputTokens, expected] of [[6999, "accent"], [7000, "warning"], [9000, "danger"]] as const) {
      await wrapper.setProps({ usage: { ...usage, inputTokens } });
      expect(wrapper.get("button").attributes("style")).toContain(`--qc-${expected}`);
    }
  });
});

describe("学习记忆面板与接续卡", () => {
  test("切换偏好不丢失输入，确认保存前不写入，关闭未保存编辑需确认", async () => {
    const wrapper = mount(AgentMemoryPanel, { props: { study: studyFlow(), memory: "旧偏好" } });
    await wrapper.get('[role="switch"]').trigger("click");
    expect(wrapper.props("study")!.settings).toHaveBeenCalledWith({ enabled: false, trackWords: false });
    await wrapper.findAll(".tab")[1].trigger("click");
    await wrapper.get("textarea").setValue("先举例");
    await wrapper.get('[aria-label="关闭记忆管理"]').trigger("click");
    expect(wrapper.emitted("close")).toBeUndefined();
    expect(wrapper.emitted("save")).toBeUndefined();
    await wrapper.get('[role="alert"] button').trigger("click");
    await wrapper.get(".primary-btn").trigger("click");
    expect(wrapper.emitted("save")?.[0]).toEqual(["先举例"]);
    await wrapper.setProps({ memory: "先举例" });
    await wrapper.get('[aria-label="关闭记忆管理"]').trigger("click");
    expect(wrapper.emitted("close")).toHaveLength(1);
  });
  test("复习记录只编辑纠正说明，二次确认删除不影响正式评分", async () => {
    const study = studyFlow();
    const wrapper = mount(AgentMemoryPanel, { props: { study, memory: "" } });
    await wrapper.get(".record-heading").trigger("click");
    await wrapper.get(".record .ghost-btn").trigger("click");
    expect(wrapper.findAll("textarea")).toHaveLength(1);
    expect(wrapper.find(".record input").exists()).toBe(false);
    await wrapper.get("textarea").setValue("辨析时间顺序");
    await wrapper.get(".record .primary-btn").trigger("click");
    await flushPromises();
    expect(study.update).toHaveBeenCalledWith({ ...review, corrections: ["辨析时间顺序"] });
    expect(review.corrections).toEqual([]);
    const remove = wrapper.findAll(".record .ghost-btn")[1];
    await remove.trigger("click");
    expect(study.remove).not.toHaveBeenCalled();
    await remove.trigger("click");
    expect(study.remove).toHaveBeenCalledWith("r");
  });
  test("接续卡使用真实成绩，点击后才请求或打开关联笔记", async () => {
    const wrapper = mount(AgentRecentStudy, { props: { topics: [review], disabled: false } });
    expect(wrapper.text()).toContain("2 张待巩固");
    expect(wrapper.emitted("send")).toBeUndefined();
    await wrapper.get(".primary-btn").trigger("click");
    expect(wrapper.emitted("send")?.[0][0]).toContain("过去完成时");
    await wrapper.findAll(".ghost-btn")[1].trigger("click");
    expect(wrapper.emitted("note")?.[0]).toEqual([review.generatedNote]);
  });
});
