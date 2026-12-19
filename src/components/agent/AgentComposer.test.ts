import { describe, expect, test, beforeEach } from "vitest";
import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import AgentComposer from "./AgentComposer.vue";
import type { NoteSummary } from "../../domain/types";

/** 仅提供输入区所需状态，发送规则与后端调用保持隔离。 */
function props() {
  return { draft: "学习", selectedPaths: [] as string[], providerId: "", providers: [], notes: [] as NoteSummary[], ready: true, running: false, loading: false, error: "" };
}
/** 构造最小笔记摘要：候选只关心路径。 */
function note(path: string): NoteSummary {
  return { path, title: path, tagsJson: "[]", aliases: [], cardCount: 0, dueCount: 0, mtime: 1 };
}
const NOTES = [note("学习/英语/语法.md"), note("学习/英语/四级.qword"), note("卡组/听力.qdeck"), note("顶层.md")];
/** 在输入框写入文本并指定光标位置，同步父级草稿，模拟受控组件与真实光标。 */
async function typeAt(wrapper: ReturnType<typeof mount>, value: string, caret = value.length): Promise<void> {
  const element = wrapper.get("textarea").element as HTMLTextAreaElement;
  element.value = value;
  element.setSelectionRange(caret, caret);
  element.dispatchEvent(new Event("input", { bubbles: true }));
  await wrapper.setProps({ draft: value });
  await nextTick();
}
/** 光标在末尾的简写。 */
async function type(wrapper: ReturnType<typeof mount>, value: string): Promise<void> {
  await typeAt(wrapper, value);
}
/** 触发键盘事件并返回事件对象，便于断言是否被拦截。 */
function press(wrapper: ReturnType<typeof mount>, init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  wrapper.get("textarea").element.dispatchEvent(event);
  return event;
}

beforeEach(() => {
  globalThis.localStorage?.clear();
});

describe("Agent 输入区交互", () => {
  test("图片粘贴转发文件，纯文字保留默认行为，只有图片也可以发送和移除", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), draft: "" } });
    const file = new File(["image"], "paste.png", { type: "image/png" });
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [file], getData: () => "" } });
    wrapper.get("textarea").element.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(wrapper.emitted("pasteImages")).toEqual([[[file]]]);
    const textEvent = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(textEvent, "clipboardData", { value: { files: [], items: [] } });
    wrapper.get("textarea").element.dispatchEvent(textEvent);
    expect(textEvent.defaultPrevented).toBe(false);
    await wrapper.setProps({ images: [{ name: "paste.png", mimeType: "image/png", dataBase64: "aW1hZ2U=" }] });
    expect(wrapper.get("img").attributes("src")).toBe("data:image/png;base64,aW1hZ2U=");
    await wrapper.get('[aria-label="发送"]').trigger("click");
    expect(wrapper.emitted("send")).toEqual([[""]]);
    await wrapper.get('[aria-label="移除图片 1"]').trigger("click");
    expect(wrapper.emitted("removeImage")).toEqual([[0]]);
    await wrapper.setProps({ readingImages: true });
    expect(wrapper.get('[aria-label="发送"]').attributes("disabled")).toBeDefined();
    wrapper.unmount();
  });

  test("中文候选确认与 Shift+Enter 不发送且不拦截默认行为", () => {
    const wrapper = mount(AgentComposer, { props: props() });
    const textarea = wrapper.get("textarea").element;
    for (const options of [{ isComposing: true }, { shiftKey: true }, { keyCode: 229 }]) {
      const event = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...options });
      textarea.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
    }
    expect(wrapper.emitted("send")).toBeUndefined();
    textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(wrapper.emitted("send")).toEqual([["学习"]]);
  });

  test.each([{ draft: " \n " }, { loading: true }, { ready: false }, { running: true }])("禁止不可发送状态的键盘提交：%j", async state => {
    const wrapper = mount(AgentComposer, { props: { ...props(), ...state } });
    await wrapper.get("textarea").trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("send")).toBeUndefined();
  });

  test("生成中停止以及引用移除均转发独立事件", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), running: true, selectedPaths: ["笔记.md"] } });
    expect(wrapper.find("select").exists()).toBe(false);
    await wrapper.get('[aria-label="停止生成"]').trigger("click");
    await wrapper.get('[aria-label="移除引用 笔记.md"]').trigger("click");
    expect(wrapper.emitted("stop")).toHaveLength(1);
    expect(wrapper.emitted("scope")).toEqual([[[]]]);
  });

  test("移除「＋ 整个知识库」按钮，改由 @ 统一引用；键盘提示只在候选打开时出现", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    expect(wrapper.text()).not.toContain("整个知识库");
    expect(wrapper.find('input[aria-label="搜索引用笔记"]').exists()).toBe(false);
    expect(wrapper.text()).not.toContain("Enter 确认");
    await type(wrapper, "@");
    expect(wrapper.text()).toContain("↑↓ 选择 · Enter 确认 · Esc 关闭");
    wrapper.unmount();
  });

  test("底栏在窄窗保持单行，不换行", () => {
    const wrapper = mount(AgentComposer, { props: props() });
    const footer = wrapper.get("textarea").element.nextElementSibling as HTMLElement;
    expect(footer.className).toContain("flex");
    expect(footer.className).not.toContain("flex-wrap");
    wrapper.unmount();
  });

  test("任意光标位置的 @ 都会打开候选浮层，邮箱不触发", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    await type(wrapper, "帮我复习 @英语");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    expect(wrapper.text()).toContain("语法.md");
    await type(wrapper, "联系 me@example.com");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("候选区分资料类型并显示父目录，文件夹由路径推导", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@");
    const options = wrapper.findAll('[role="option"]');
    const paths = options.map(option => option.attributes("title"));
    expect(paths).toContain("Markdown 笔记 · 学习/英语/语法.md");
    expect(paths).toContain("单词组 · 学习/英语/四级.qword");
    expect(paths).toContain("独立卡组 · 卡组/听力.qdeck");
    expect(paths).toContain("文件夹 · 学习/英语/");
    const grammar = options.find(option => option.attributes("title")?.includes("语法.md"))!;
    expect(grammar.text()).toContain("学习/英语/");
    wrapper.unmount();
  });

  test("浮层脱离文档流，不改变输入框高度", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    const input = wrapper.get("textarea");
    Object.defineProperty(input.element, "scrollHeight", { configurable: true, get: () => 48 });
    await type(wrapper, "@");
    expect(wrapper.get('[role="listbox"]').classes()).toContain("mention-popover");
    expect(input.element.style.height).toBe("48px");
    wrapper.unmount();
  });

  test("输入关键词后继续在原输入框过滤，无需切换焦点", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@");
    await type(wrapper, "@四级");
    expect(wrapper.findAll('[role="option"]').map(option => option.text())).toEqual([expect.stringContaining("四级.qword")]);
    expect(wrapper.find('input[aria-label="搜索引用笔记"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("Enter 确认候选不发送消息，只移除当前 @关键词 并恢复光标", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await typeAt(wrapper, "帮我复习 @四级，重点看错题", 8);
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    const event = press(wrapper, { key: "Enter" });
    await nextTick();
    expect(event.defaultPrevented).toBe(true);
    expect(wrapper.emitted("send")).toBeUndefined();
    expect(wrapper.emitted("draft")?.slice(-1)[0]).toEqual(["帮我复习 ，重点看错题"]);
    expect(wrapper.emitted("scope")).toEqual([[["学习/英语/四级.qword"]]]);
    expect(wrapper.get("textarea").element.selectionStart).toBe(5);
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("Tab 同样确认候选，Esc 关闭并保留草稿", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@语法");
    const escape = press(wrapper, { key: "Escape" });
    await nextTick();
    expect(escape.defaultPrevented).toBe(true);
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    expect(wrapper.get("textarea").element.value).toBe("@语法");
    expect(wrapper.emitted("scope")).toBeUndefined();
    // 同一处触发被 Esc 关闭后继续输入不会重开；换一处新的 @ 才会重新打开。
    await type(wrapper, "@语法讲解");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    await type(wrapper, "再复习 @语法");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    press(wrapper, { key: "Tab" });
    await nextTick();
    expect(wrapper.emitted("scope")).toEqual([[["学习/英语/语法.md"]]]);
    expect(wrapper.emitted("send")).toBeUndefined();
    wrapper.unmount();
  });

  test("方向键切换高亮，aria-activedescendant 跟随", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@");
    const first = wrapper.get("textarea").attributes("aria-activedescendant");
    press(wrapper, { key: "ArrowDown" });
    await nextTick();
    const second = wrapper.get("textarea").attributes("aria-activedescendant");
    expect(second).not.toBe(first);
    expect(wrapper.findAll('[role="option"]')[1].attributes("aria-selected")).toBe("true");
    press(wrapper, { key: "ArrowUp" });
    await nextTick();
    expect(wrapper.get("textarea").attributes("aria-activedescendant")).toBe(first);
    wrapper.unmount();
  });

  test("没有匹配候选时 Enter 既不误选也不误发", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@不存在的资料");
    expect(wrapper.text()).toContain("没有匹配的资料");
    press(wrapper, { key: "Enter" });
    await nextTick();
    expect(wrapper.emitted("scope")).toBeUndefined();
    expect(wrapper.emitted("send")).toBeUndefined();
    expect(wrapper.get("textarea").element.value).toBe("@不存在的资料");
    wrapper.unmount();
  });

  test("空知识库与没有匹配给出不同提示", async () => {
    const empty = mount(AgentComposer, { props: props() });
    await type(empty, "@");
    expect(empty.text()).toContain("知识库中暂无资料");
    const filled = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(filled, "@zzz");
    expect(filled.text()).toContain("没有匹配的资料");
    expect(filled.text()).not.toContain("知识库中暂无资料");
    empty.unmount();
    filled.unmount();
  });

  test("连续引用去重：重复选择同一资料不再追加", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@语法");
    press(wrapper, { key: "Enter" });
    await nextTick();
    await wrapper.setProps({ selectedPaths: ["学习/英语/语法.md"] });
    await type(wrapper, "@语法");
    press(wrapper, { key: "Enter" });
    await nextTick();
    expect(wrapper.emitted("scope")).toEqual([[["学习/英语/语法.md"]]]);
    expect(wrapper.emitted("draft")?.slice(-1)[0]).toEqual([""]);
    wrapper.unmount();
  });

  test("最近使用只在内存中优先展示，不写入全局存储", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@听力");
    press(wrapper, { key: "Enter" });
    await nextTick();
    await type(wrapper, "@");
    expect(wrapper.text()).toContain("最近使用");
    expect(wrapper.findAll('[role="option"]')[0].attributes("title")).toContain("卡组/听力.qdeck");
    expect(globalThis.localStorage.getItem("quailcard.agent.mentionRecent")).toBeNull();
    // 重新挂载后没有最近使用：排序偏好不跨实例持久化。
    const fresh = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(fresh, "@");
    expect(fresh.text()).not.toContain("最近使用");
    fresh.unmount();
    wrapper.unmount();
  });

  test("光标移开或焦点移出后丢弃过期选区", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    const element = wrapper.get("textarea").element as HTMLTextAreaElement;
    await type(wrapper, "@语法");
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    element.setSelectionRange(0, 0);
    element.dispatchEvent(new KeyboardEvent("keyup", { key: "ArrowLeft", bubbles: true }));
    await nextTick();
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    press(wrapper, { key: "Enter" });
    await nextTick();
    expect(wrapper.emitted("scope")).toBeUndefined();
    await type(wrapper, "@语法");
    element.dispatchEvent(new FocusEvent("blur"));
    await nextTick();
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    expect(wrapper.get("textarea").element.value).toBe("@语法");
    wrapper.unmount();
  });

  test("退格在引用标签边界删除最后一个引用", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), draft: "", selectedPaths: ["学习/英语/语法.md", "顶层.md"] } });
    const textarea = wrapper.get("textarea").element;
    textarea.setSelectionRange(0, 0);
    const event = press(wrapper, { key: "Backspace" });
    expect(event.defaultPrevented).toBe(true);
    expect(wrapper.emitted("scope")).toEqual([[["学习/英语/语法.md"]]]);
    wrapper.unmount();
  });

  test("中文输入法组字期间不选候选也不发送", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@");
    wrapper.get("textarea").element.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    await nextTick();
    expect(wrapper.find('[role="listbox"]').exists()).toBe(false);
    const event = press(wrapper, { key: "Enter", keyCode: 229 });
    expect(event.defaultPrevented).toBe(false);
    expect(wrapper.emitted("scope")).toBeUndefined();
    expect(wrapper.emitted("send")).toBeUndefined();
    wrapper.get("textarea").element.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
    await nextTick();
    expect(wrapper.find('[role="listbox"]').exists()).toBe(true);
    wrapper.unmount();
  });

  test("鼠标点选候选保留输入框焦点", async () => {
    const wrapper = mount(AgentComposer, { props: { ...props(), notes: NOTES } });
    await type(wrapper, "@顶层");
    await wrapper.findAll('[role="option"]')[0].trigger("mousedown");
    await nextTick();
    expect(wrapper.emitted("scope")).toEqual([[["顶层.md"]]]);
    expect(wrapper.get("textarea").element.value).toBe("");
    wrapper.unmount();
  });

  test("左侧底栏提供 context 与 study 两个具名插槽", () => {
    const wrapper = mount(AgentComposer, {
      props: props(),
      slots: { context: '<span class="ctx">32%</span>', study: '<button class="note">学习笔记</button>' },
    });
    expect(wrapper.get(".ctx").text()).toBe("32%");
    expect(wrapper.get("button.note").text()).toBe("学习笔记");
    wrapper.unmount();
  });

  test("输入高度封顶，草稿清空后收缩", async () => {
    const wrapper = mount(AgentComposer, { props: props() });
    const input = wrapper.get("textarea");
    let height = 350;
    Object.defineProperty(input.element, "scrollHeight", { configurable: true, get: () => height });
    await type(wrapper, "学习@");
    expect(wrapper.emitted("draft")?.[0]).toEqual(["学习@"]);
    expect(input.element.style.height).toBe("200px");
    expect(input.element.style.overflowY).toBe("auto");
    height = 48;
    await wrapper.setProps({ draft: "" });
    expect(input.element.style.height).toBe("48px");
    expect(input.element.style.overflowY).toBe("hidden");
  });

  test("展示待引用消息条并支持一键取消引用", async () => {
    const wrapper = mount(AgentComposer, {
      props: {
        ...props(),
        quotedMessage: { messageId: "m1", role: "assistant", excerpt: "这是被引用的回答" },
      },
    });
    expect(wrapper.get('[aria-label="引用消息预览"]').text()).toContain("引用「学习 Agent」");
    expect(wrapper.get('[aria-label="引用消息预览"]').text()).toContain("这是被引用的回答");
    await wrapper.get('[aria-label="取消引用消息"]').trigger("click");
    expect(wrapper.emitted("clearQuote")).toHaveLength(1);
    wrapper.unmount();
  });
});
