import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, describe, expect, test, vi } from "vitest";
import WordLookupPopover from "./WordLookupPopover.vue";
import type { AppendWordGroupResult, DictionaryEntry } from "../domain/types";

vi.mock("../services/stores/reviewStore", () => ({
  synthesizeSpeech: vi.fn().mockResolvedValue(""),
}));

describe("划词查词与收词浮窗", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  test("展示 ECDICT 音标、星级、中文释义与词形变化，并一键加入目标单词组", async () => {
    const entry: DictionaryEntry = {
      word: "ephemeral",
      phonetic: "ɪˈfemərəl",
      translation: "a. 短暂的\\n转瞬即逝的",
      definition: null,
      pos: null,
      collins: 3,
      oxford: 1,
      bnc: 15628,
      frq: 14116,
      exchange: "s:ephemerals",
    };
    const appendEntry = vi.fn(async (): Promise<AppendWordGroupResult> => ({
      path: "英语/考研核心.qword",
      title: "考研核心",
      added: true,
      duplicate: false,
    }));
    const wrapper = mount(WordLookupPopover, {
      props: {
        word: "ephemeral",
        x: 240,
        y: 160,
        wordGroups: [{ path: "英语/考研核心.qword", title: "考研核心" }],
        defaultFolder: "英语",
        example: "Fame is often ephemeral.",
        lookupWord: vi.fn(async () => entry),
        appendEntry,
      },
      attachTo: document.body,
    });
    await flushPromises();

    const text = document.body.textContent ?? "";
    expect(text).toContain("/ɪˈfemərəl/");
    expect(text).toContain("牛津 3000");
    expect(text).toContain("柯林斯 ★★★");
    expect(text).toContain("复数 ephemerals");

    const addButton = Array.from(document.body.querySelectorAll("button"))
      .find((btn) => btn.textContent?.includes("加入单词组")) as HTMLButtonElement;
    expect(addButton).toBeTruthy();
    addButton.click();
    await flushPromises();

    expect(appendEntry).toHaveBeenCalledWith({
      targetPath: "英语/考研核心.qword",
      folder: "英语",
      word: "ephemeral",
      phonetic: "/ɪˈfemərəl/",
      meaning: "a. 短暂的\n转瞬即逝的",
      example: "Fame is often ephemeral.",
    });
    expect(wrapper.emitted("added")?.[0]?.[0]).toMatchObject({ title: "考研核心", added: true });
    wrapper.unmount();
  });

  test("输入法组字中的 Escape 不会关闭手填释义，重复收录显示完整的单词组名", async () => {
    const title = "长名称".repeat(30);
    const wrapper = mount(WordLookupPopover, {
      props: {
        word: "ephemeral", x: 308, y: 230, wordGroups: [], defaultFolder: "",
        lookupWord: async () => null,
        appendEntry: async () => ({ path: "旧词.qword", title, added: false, duplicate: true }),
      },
      attachTo: document.body,
    });
    await flushPromises();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", isComposing: true }));
    expect(wrapper.emitted("close")).toBeUndefined();
    const collect = document.querySelector<HTMLButtonElement>('.lookup-panel .primary-btn')!;
    collect.click();
    await flushPromises();
    expect(collect.title).toBe(`已在「${title}」中`);
    expect(collect.disabled).toBe(true);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(wrapper.emitted("close")).toHaveLength(1);
    wrapper.unmount();
  });

  test("词典未收录时支持手填释义并加入默认生词本", async () => {
    const appendEntry = vi.fn(async (): Promise<AppendWordGroupResult> => ({
      path: "生词本.qword",
      title: "生词本",
      added: true,
      duplicate: false,
    }));
    const wrapper = mount(WordLookupPopover, {
      props: {
        word: "quailcard",
        x: 200,
        y: 120,
        wordGroups: [],
        defaultFolder: "",
        lookupWord: vi.fn(async () => null),
        appendEntry,
      },
      attachTo: document.body,
    });
    await flushPromises();

    const meaningInput = document.body.querySelector('input[aria-label="手填释义"]') as HTMLInputElement;
    expect(meaningInput).toBeTruthy();
    meaningInput.value = "记忆卡片应用";
    meaningInput.dispatchEvent(new Event("input"));
    await flushPromises();

    const addButton = Array.from(document.body.querySelectorAll("button"))
      .find((btn) => btn.textContent?.includes("加入单词组")) as HTMLButtonElement;
    addButton.click();
    await flushPromises();

    expect(appendEntry).toHaveBeenCalledWith({
      targetPath: null,
      folder: "",
      word: "quailcard",
      phonetic: "",
      meaning: "记忆卡片应用",
      example: "",
    });
    wrapper.unmount();
  });
});
