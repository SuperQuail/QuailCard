import { mount } from "@vue/test-utils";
import { afterEach, describe, expect, test } from "vitest";
import { setPlatform } from "../../services/platform";
import StudySettings from "./StudySettings.vue";

// 平台为共享响应式状态；测试结束恢复桌面，避免禁用项影响后续用例。
afterEach(() => setPlatform("desktop"));

describe("学习设置", () => {
  test("按复习与语音模拟面试分组", () => {
    const wrapper = mount(StudySettings, { props: { aiGradingEnabled: false } });
    expect(wrapper.get("h2").text()).toBe("学习");
    expect(wrapper.findAll(".setting-section-title").map((title) => title.text())).toEqual([
      "复习",
      "语音模拟面试",
    ]);
    expect(wrapper.text()).toContain("问答卡 AI 评分");
    expect(wrapper.text()).toContain("每日新卡上限");
    expect(wrapper.text()).toContain("面试官语音读题");
    expect(wrapper.text()).not.toContain("（DeepSeek TTS）");
    wrapper.unmount();
  });

  test("点击 AI 评分开关上抛开启事件", async () => {
    const wrapper = mount(StudySettings, { props: { aiGradingEnabled: false } });
    await wrapper.get('[aria-label="开启 AI 评分"]').trigger("click");
    expect(wrapper.emitted("update-ai-grading")).toEqual([[true]]);
    wrapper.unmount();
  });

  test("修改每日上限后保存上抛归一化结果", async () => {
    const wrapper = mount(StudySettings, { props: { aiGradingEnabled: false } });
    const save = wrapper.findAll("button").find((button) => button.text().includes("保存"))!;
    expect(save.attributes("disabled")).toBeDefined();
    await wrapper.get('[aria-label="每日新卡上限"]').setValue("30");
    await wrapper.get('[aria-label="每日总复习上限"]').setValue("200");
    await save.trigger("click");
    expect(wrapper.emitted("save-review-limits")).toEqual([[{ dailyNewLimit: 30, dailyReviewLimit: 200 }]]);
    wrapper.unmount();
  });

  test("切换语音识别引擎上抛完整语音设置", async () => {
    const wrapper = mount(StudySettings, { props: { aiGradingEnabled: false } });
    const select = wrapper.get('select[aria-label="语音识别引擎"]');
    expect((select.element as HTMLSelectElement).value).toBe("deepseek");
    await select.setValue("local_whisper");
    expect(wrapper.emitted("save-voice-settings")).toEqual([[{
      asrEngine: "local_whisper",
      asrProviderId: null,
      autoSubmitAfterVoice: false,
      ttsEnabled: false,
    }]]);
    wrapper.unmount();
  });

  test("Android 只禁用本地 Whisper 选项，DeepSeek 仍可选择", () => {
    setPlatform("android");
    const wrapper = mount(StudySettings, { props: { aiGradingEnabled: false } });
    const select = wrapper.get('select[aria-label="语音识别引擎"]');
    expect(select.get('option[value="local_whisper"]').attributes("disabled")).toBeDefined();
    expect(select.get('option[value="deepseek"]').attributes("disabled")).toBeUndefined();
    wrapper.unmount();
  });
});
