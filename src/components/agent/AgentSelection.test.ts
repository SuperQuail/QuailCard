import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { defineComponent } from "vue";
import AgentSelection from "./AgentSelection.vue";
import { synthesizeTextSpeech } from "../../api/backend";
import { synthesizeSpeech } from "../../services/stores/reviewStore";
import { textSpeechState } from "../../services/textSpeech";
import type { AppendWordGroupResult } from "../../domain/types";

vi.mock("../../api/backend", () => ({ synthesizeTextSpeech: vi.fn() }));

vi.mock("../../services/stores/reviewStore", () => ({
  synthesizeSpeech: vi.fn().mockResolvedValue(""),
}));

/** 查词浮窗替身：只验证传参与事件转发，不触碰后端。 */
const WordLookupPopoverStub = defineComponent({
  name: "WordLookupPopover",
  props: {
    word: { type: String, required: true },
    example: { type: String, default: "" },
    x: { type: Number, required: true },
    y: { type: Number, required: true },
    wordGroups: { type: Array, default: () => [] },
    defaultFolder: { type: String, default: "" },
  },
  emits: ["added", "close"],
  template: `<div class="lookup-stub" :data-word="word" :data-example="example" :data-folder="defaultFolder">
    <button type="button" class="lookup-add" @click="$emit('added', { path: '生词本.qword', title: '生词本', added: true, duplicate: false })">加入</button>
    <button type="button" class="lookup-close" @click="$emit('close')">关闭</button>
  </div>`,
});

const RECT = { left: 200, right: 320, top: 300, bottom: 320, width: 120, height: 20 } as DOMRect;

let container: HTMLElement;
let reply: HTMLElement;

/** 在正文里选中一段文字并触发鼠标抬起。 */
function select(text: string, target: HTMLElement = reply): void {
  const node = target.firstChild as Text;
  const start = (node.textContent ?? "").indexOf(text);
  expect(start).toBeGreaterThanOrEqual(0);
  const range = document.createRange();
  range.setStart(node, start);
  range.setEnd(node, start + text.length);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  window.dispatchEvent(new MouseEvent("mouseup", { button: 0, bubbles: true }));
}

/** 读取浮条上的按钮文案。 */
function barLabels(): string[] {
  return Array.from(document.body.querySelectorAll(".selection-bar button"))
    .map((button) => button.textContent?.trim() ?? "");
}

/** 按文案点击浮层按钮。 */
function click(text: string): void {
  const button = Array.from(document.body.querySelectorAll("button"))
    .find((item) => item.textContent?.includes(text)) as HTMLButtonElement | undefined;
  expect(button).toBeTruthy();
  button?.click();
}

function mountSelection(translate = vi.fn(async () => "名声往往转瞬即逝。")) {
  return mount(AgentSelection, {
    props: { container, wordGroups: [{ path: "英语/核心.qword", title: "核心" }], translate, sessionId: "s1" },
    global: { stubs: { WordLookupPopover: WordLookupPopoverStub } },
    attachTo: document.body,
  });
}

beforeEach(() => {
  vi.spyOn(Range.prototype, "getBoundingClientRect").mockReturnValue(RECT);
  container = document.createElement("div");
  reply = document.createElement("div");
  reply.setAttribute("data-agent-reply", "m1");
  reply.textContent = "Fame is often ephemeral. 现在完成时表示对现在的影响。";
  container.appendChild(reply);
  const outside = document.createElement("div");
  outside.textContent = "用户自己的消息 ephemeral";
  container.appendChild(outside);
  document.body.appendChild(container);
});

afterEach(() => {
  document.body.innerHTML = "";
  window.getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe("Agent 划词浮条", () => {
  test.each(["中文句子。", "take off", "中文 English。\n第二段", "Long English sentence. ".repeat(20).trim()])(
    "点击才合成选区，切换会话丢弃迟到音频 %s", async (text) => {
      let resolve!: (value: string) => void;
      const pending = new Promise<string>((done) => { resolve = done; });
      vi.mocked(synthesizeTextSpeech).mockReturnValueOnce(pending);
      const Audio = vi.fn();
      vi.stubGlobal("Audio", Audio);
      const wrapper = mountSelection();
      reply.textContent = text;
      select(text);
      await flushPromises();
      expect(barLabels()).toEqual(expect.arrayContaining(["翻译", "解释", "追问", "复制", "朗读"]));
      expect(synthesizeTextSpeech).not.toHaveBeenCalled();
      click("朗读");
      await flushPromises();
      expect(synthesizeTextSpeech).toHaveBeenCalledWith(text.split("\n")[0]);
      expect(synthesizeSpeech).not.toHaveBeenCalled();
      expect(document.body.querySelector('[aria-label="朗读播放器"]')).not.toBeNull();
      await wrapper.setProps({ sessionId: "s2" });
      resolve("late");
      await flushPromises();
      expect(Audio).not.toHaveBeenCalled();
      expect(document.body.querySelector('[aria-label="朗读播放器"]')).toBeNull();
      wrapper.unmount();
    },
  );

  test("连续同文段落高亮匹配原文位置，切段和会话切换后不残留", async () => {
    const highlights = new Map<string, { range: Range }>();
    vi.stubGlobal("CSS", { highlights });
    vi.stubGlobal("Highlight", class { constructor(public range: Range) {} });
    vi.stubGlobal("Audio", class { play = vi.fn(); pause = vi.fn(); });
    vi.mocked(synthesizeTextSpeech).mockResolvedValueOnce("first").mockResolvedValueOnce("second");
    const wrapper = mountSelection();
    reply.textContent = "前缀相同\n相同后缀";
    select("相同\n相同");
    await flushPromises();
    click("朗读");
    await flushPromises();
    expect(highlights.get("quailcard-speaking")?.range.startOffset).toBe(2);
    document.querySelector<HTMLButtonElement>('[aria-label="下一段"]')!.click();
    await flushPromises();
    expect(highlights.get("quailcard-speaking")?.range.startOffset).toBe(5);
    expect(reply.textContent).toBe("前缀相同\n相同后缀");
    await wrapper.setProps({ sessionId: "s2" });
    expect(highlights.size).toBe(0);
    wrapper.unmount();
  });

  test("单词保留词典真人发音，卸载后不再播放", async () => {
    const pause = vi.fn();
    const play = vi.fn();
    vi.stubGlobal("Audio", class {
      play = play;
      pause = pause;
    });
    vi.mocked(synthesizeSpeech).mockResolvedValueOnce("word-audio");
    const wrapper = mountSelection();
    select("ephemeral.");
    await flushPromises();
    click("朗读");
    await flushPromises();
    expect(synthesizeSpeech).toHaveBeenCalledWith("ephemeral");
    expect(synthesizeTextSpeech).not.toHaveBeenCalled();
    expect(play).toHaveBeenCalledOnce();
    wrapper.unmount();
    expect(pause).toHaveBeenCalledOnce();
    expect(textSpeechState.value.status).toBe("idle");
  });

  test("英文单词提供查词、朗读、收词与解释，并上报查词与收词结果", async () => {
    const wrapper = mountSelection();
    select("ephemeral");
    await flushPromises();

    expect(barLabels()).toEqual(expect.arrayContaining(["查词", "收词", "朗读", "解释"]));
    expect(barLabels()).not.toContain("翻译");
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([true]);

    click("查词");
    await flushPromises();
    const stub = document.body.querySelector(".lookup-stub") as HTMLElement;
    expect(stub.dataset.word).toBe("ephemeral");
    expect(stub.dataset.example).toBe("Fame is often ephemeral.");
    expect(stub.dataset.folder).toBe("");
    expect(wrapper.emitted("lookup")?.[0]).toEqual(["ephemeral", "Fame is often ephemeral."]);

    (document.body.querySelector(".lookup-add") as HTMLButtonElement).click();
    await flushPromises();
    expect(wrapper.emitted("added")?.[0]?.[0]).toMatchObject({ title: "生词本", added: true } satisfies Partial<AppendWordGroupResult>);

    (document.body.querySelector(".lookup-close") as HTMLButtonElement).click();
    await flushPromises();
    expect(document.body.querySelector(".lookup-stub")).toBeNull();
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([false]);
    wrapper.unmount();
  });

  test("中文知识点提供解释、追问与复制，并把选区作为背景填入草稿", async () => {
    const wrapper = mountSelection();
    select("现在完成时");
    await flushPromises();

    expect(barLabels()).toEqual(expect.arrayContaining(["解释", "追问", "复制"]));
    expect(barLabels()).not.toContain("查词");

    click("解释");
    await flushPromises();
    expect(wrapper.emitted("ask")?.[0]?.[0]).toContain("现在完成时");
    expect(document.body.querySelector(".selection-bar")).toBeNull();
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([false]);

    select("现在完成时");
    await flushPromises();
    click("追问");
    await flushPromises();
    expect(wrapper.emitted("ask")?.[1]?.[0]).toContain("我的问题是：");
    wrapper.unmount();
  });

  test("句子翻译在独立浮窗展示，可复制译文，失败后可重试", async () => {
    const translate = vi.fn()
      .mockRejectedValueOnce(new Error("模型繁忙"))
      .mockResolvedValueOnce("名声往往转瞬即逝。");
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const wrapper = mountSelection(translate);
    select("Fame is often ephemeral.");
    await flushPromises();

    expect(barLabels()).toEqual(expect.arrayContaining(["翻译", "朗读", "解释"]));
    click("翻译");
    await flushPromises();
    expect(translate).toHaveBeenCalledWith("Fame is often ephemeral.");
    expect(document.body.textContent).toContain("模型繁忙");

    click("重试");
    await flushPromises();
    expect(translate).toHaveBeenCalledTimes(2);
    expect(document.body.textContent).toContain("名声往往转瞬即逝。");

    click("复制译文");
    await flushPromises();
    expect(writeText).toHaveBeenCalledWith("名声往往转瞬即逝。");
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([true]);
    wrapper.unmount();
  });

  test("选区不在 Agent 正文内或已折叠时不出现浮条", async () => {
    const wrapper = mountSelection();
    select("ephemeral", container.querySelectorAll("div")[1] as HTMLElement);
    await flushPromises();
    expect(document.body.querySelector(".selection-bar")).toBeNull();

    select("ephemeral");
    await flushPromises();
    expect(document.body.querySelector(".selection-bar")).not.toBeNull();

    window.getSelection()?.removeAllRanges();
    window.dispatchEvent(new MouseEvent("mouseup", { button: 0, bubbles: true }));
    await flushPromises();
    expect(document.body.querySelector(".selection-bar")).toBeNull();
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([false]);
    wrapper.unmount();
  });

  test("Esc 与切换会话都会收起浮层", async () => {
    const wrapper = mountSelection();
    select("ephemeral");
    await flushPromises();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await flushPromises();
    expect(document.body.querySelector(".selection-bar")).toBeNull();

    select("ephemeral");
    await flushPromises();
    click("查词");
    await flushPromises();
    expect(document.body.querySelector(".lookup-stub")).not.toBeNull();
    await wrapper.setProps({ sessionId: "s2" });
    await flushPromises();
    expect(document.body.querySelector(".lookup-stub")).toBeNull();
    expect(wrapper.emitted("active")?.slice(-1)[0]).toEqual([false]);
    wrapper.unmount();
  });
});
