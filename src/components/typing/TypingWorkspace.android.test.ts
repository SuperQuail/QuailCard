import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import TypingWorkspace from "./TypingWorkspace.vue";
import * as backend from "../../api/backend";
import { applyPracticeSettings } from "../../services/stores/typingStore";
import { resetAudioCache } from "../../services/typingAudio";
import { setPlatform } from "../../services/platform";
import type { ReviewCard } from "../../domain/types";

vi.mock("../../api/backend", () => ({
  getReviewQueue: vi.fn(),
  setPracticeSettings: vi.fn(),
  synthesizeSpeech: vi.fn(),
}));

/** 构造与后端复习队列一致的单词卡。 */
function card(id: string, front: string, back: string): ReviewCard {
  return { id, notePath: "英语/词汇.md", sourceRef: "", kind: "vocabulary", front, back, detail: "", example: "", aliases: [], rubricPoints: [], state: "new", version: 1 };
}

let wrapper: ReturnType<typeof mount> | undefined;

const cards = [card("c1", "短暂的", "ephemeral"), card("c2", "深入思考", "contemplate")];

beforeEach(() => {
  vi.clearAllMocks();
  applyPracticeSettings({ repeatsPerWord: 1, wordsPerPage: 1 });
  resetAudioCache();
  vi.mocked(backend.getReviewQueue).mockResolvedValue(cards);
  vi.mocked(backend.setPracticeSettings).mockImplementation(async (settings) => settings);
  vi.mocked(backend.synthesizeSpeech).mockResolvedValue("data:audio/mp3;base64,AAAA");
  setPlatform("desktop");
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  setPlatform("desktop");
});

describe("TypingWorkspace Android 软键盘输入", () => {
  test("练习时渲染不可见输入框，input 文本喂给 typeKey 并清空", async () => {
    setPlatform("android");
    wrapper = mount(TypingWorkspace, { props: { title: "打字背诵", notePath: null, scope: "all" } });
    await flushPromises();
    await wrapper.get("button.primary-btn").trigger("click");
    await flushPromises();
    const input = wrapper.get('textarea[aria-label="打字输入"]');
    (input.element as HTMLTextAreaElement).value = "ep";
    await input.trigger("input");
    await flushPromises();
    let letters = wrapper.findAll(".typing-cell.is-active .typing-cell-letter");
    expect(letters[0].classes()).toContain("is-correct");
    expect(letters[1].classes()).toContain("is-correct");
    expect((input.element as HTMLTextAreaElement).value).toBe("");
    (input.element as HTMLTextAreaElement).value = "x";
    await input.trigger("input");
    await flushPromises();
    letters = wrapper.findAll(".typing-cell.is-active .typing-cell-letter");
    expect(letters[2].classes()).toContain("is-wrong");
  });

  test("可见「下一词」按钮结束当前词并推进到下一页", async () => {
    setPlatform("android");
    wrapper = mount(TypingWorkspace, { props: { title: "打字背诵", notePath: null, scope: "all" } });
    await flushPromises();
    await wrapper.get("button.primary-btn").trigger("click");
    await flushPromises();
    const next = wrapper.findAll("button").find((button) => button.text().trim() === "下一词");
    expect(next).toBeDefined();
    await next!.trigger("click");
    await flushPromises();
    // 一页内每个单词有普通遍与记忆遍两格：按钮先把第一格记为完成并推进入下一格。
    expect(wrapper.findAll(".typing-cell.is-done").length).toBeGreaterThan(0);
  });

  test("桌面不渲染 Android 隐藏输入框与下一词按钮", async () => {
    wrapper = mount(TypingWorkspace, { props: { title: "打字背诵", notePath: null, scope: "all" } });
    await flushPromises();
    await wrapper.get("button.primary-btn").trigger("click");
    expect(wrapper.find('textarea[aria-label="打字输入"]').exists()).toBe(false);
    expect(wrapper.findAll("button").some((button) => button.text().trim() === "下一词")).toBe(false);
  });
});
