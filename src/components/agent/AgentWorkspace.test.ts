import { describe, expect, test, vi } from "vitest";
import { mount } from "@vue/test-utils";
import { reactive, nextTick } from "vue";
import type { AgentStudyFlow } from "../../composables/useAgentStudy";
import type { AgentSession } from "../../domain/agent";
import AgentWorkspace from "./AgentWorkspace.vue";
import AgentText from "./AgentText.vue";
import Ribbon from "../Ribbon.vue";
import type { NoteSummary, ProviderSummary } from "../../domain/types";
/** 最小工作区输入保持组件测试与后端业务隔离。 */
function props() {
  return { session: null, sessions: [], run: null, draft: "学习", selectedPaths: [], providerId: "model", providers: [{ id: "model", name: "测试", model: "demo", hasCredential: true } as ProviderSummary], notes: [{ path: "a.md", title: "A" } as NoteSummary], memory: "", error: "", loading: false, sending: false, aiGrading: false, reviewFlow: vi.fn() };
}
describe("Agent 工作区入口与范围", () => {
  test("左侧机器人点击只发出打开事件", async () => {
    const wrapper = mount(Ribbon, { props: { treeOpen: true, dueCount: 0, dark: false } });
    await wrapper.get('[aria-label="打开学习 Agent"]').trigger("click"); expect(wrapper.emitted("open-agent")).toHaveLength(1);
  });
  test.each([
    ["updated", "已更新卡片，参与复习的卡片从 1 张变为 2 张"],
    ["deleted", "已移入回收站，参与复习的卡片从 2 张变为 1 张"],
  ])("卡片维护结果 %s 只展示摘要", (state, content) => {
    const data = { state, front: '{"raw":"内部数据"}', path: "12345678-1234-1234-1234-123456789abc.md" };
    const messages = [{ id: "result", role: "assistant" as const, kind: "card", content, data }];
    const session = { id: "s", title: "学习", formatVersion: 1, updatedAt: 0, messages, summary: "", selectedPaths: [] };
    const wrapper = mount(AgentWorkspace, { props: { ...props(), session } });
    expect(wrapper.get('article[aria-label="学习 Agent"]').text()).toBe(content);
    wrapper.unmount();
  });
  test("连续三十次调用只占一行，用户消息隔开下一组且历史记录保持原样", () => {
    const calls = Array.from({ length: 31 }, (_, i) => ({
      id: `m${i}`, role: "assistant", kind: "tool_calls", content: "隐藏的内容",
      data: { rows: [{ id: `r${i}`, name: "list_cards", state: "ok", summary: "工具执行完成", traceSessionId: "s" }] },
    }));
    const messages = [...calls.slice(0, 30), { id: "ask", role: "user", kind: "text", content: "再读一张", data: null }, calls[30]];
    const session = { id: "s", title: "学习", formatVersion: 1, updatedAt: 0, messages, summary: "", selectedPaths: [] };
    const wrapper = mount(AgentWorkspace, { props: { ...props(), session } });
    const cards = wrapper.findAll(".safe-tools summary");
    expect(cards).toHaveLength(2);
    expect(cards[0].text()).toContain("读取卡片");
    expect(cards[0].text()).toContain("30 次调用");
    expect(cards[1].text()).not.toContain("次调用");
    expect(wrapper.findAll("article")).toHaveLength(3);
    expect(wrapper.find(".inspection").exists()).toBe(false);
    expect(wrapper.text()).not.toContain("隐藏的内容");
    expect(session.messages).toHaveLength(32);
    expect(calls[0].data.rows).toHaveLength(1);
    wrapper.unmount();
  });
  test("指定笔记和发送是独立明确事件", async () => {
    const wrapper = mount(AgentWorkspace, { props: props() });
    expect(wrapper.findAll("button").some(button => button.text().includes("整个知识库"))).toBe(false);
    const input = wrapper.get('textarea[aria-label="给 Agent 发消息"]');
    await input.setValue("学习@a");
    await input.trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("send")).toBeUndefined();
    expect(wrapper.emitted("scope")?.[0]).toEqual([["a.md"]]);
    await wrapper.get('textarea[aria-label="给 Agent 发消息"]').trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("send")?.[0]).toEqual(["学习"]);
  });
  test("模型未配置时发送禁用并显示设置入口", () => {
    const wrapper = mount(AgentWorkspace, { props: { ...props(), providers: [] } });
    expect(wrapper.text()).toContain("先配置模型");
    expect(wrapper.findAll("button").find(button => button.text() === "发送")?.attributes("disabled")).toBeDefined();
  });
  test("聊天 HTML 按文字显示，笔记引用发出站内事件", async () => {
    const wrapper = mount(AgentText, { props: { text: '<img src=x onerror="evil()">\n\n[笔记](a.md)' } });
    expect(wrapper.find("img").exists()).toBe(false);
    await wrapper.get("button").trigger("click"); expect(wrapper.emitted("note")?.[0]).toEqual(["a.md"]);
  });
});

/** 使用独立模拟流验证工作区只分发操作，不访问真实知识库。 */
function studyProps() {
  const session: AgentSession = { id: "s", title: "学习", formatVersion: 1, updatedAt: 0, summary: "", selectedPaths: [],
    messages: [{ id: "done", kind: "text", role: "assistant", content: "已完成的回答", data: null }],
    contextUsage: { providerId: "model", model: "demo", inputTokens: 100, contextWindow: 100 } as AgentSession["contextUsage"] };
  const study = { state: reactive({ phase: "idle", calls: [], error: "", compacting: false }),
    generate: vi.fn(), retry: vi.fn(), cancel: vi.fn(), undo: vi.fn() } as unknown as AgentStudyFlow;
  return { ...props(), session, study };
}

test("满上下文和聊天运行时仍能整理，停止聊天和取消整理相互独立", async () => {
  const input = studyProps();
  const { study } = input;
  const wrapper = mount(AgentWorkspace, { props: { ...input, sending: true } });
  expect(wrapper.get('[aria-label="上下文窗口"]').text()).toBe("100%");
  await wrapper.get(".study-button").trigger("click");
  expect(study.generate).toHaveBeenCalledOnce();
  study.state.phase = "preparing";
  study.state.progress = { sessionId: "s", requestId: "r", stage: "generating", completed: 2, total: 12,
    estimatedInput: 80000, dialogues: 17, reviews: 12, words: 6, model: "demo" };
  await nextTick();
  expect(wrapper.get(".study-button").text()).toContain("2/12");
  await wrapper.get(".study-button").trigger("click");
  const details = wrapper.get('[aria-label="学习笔记详情"]');
  expect(details.text()).toContain("对话 17");
  expect(details.get('progress').attributes()).toMatchObject({ value: "2", max: "12" });
  expect(study.generate).toHaveBeenCalledOnce();
  await wrapper.get('[aria-label="停止生成"]').trigger("click");
  expect(study.cancel).not.toHaveBeenCalled();
  await wrapper.get('[aria-label="取消整理"]').trigger("click");
  expect(study.cancel).toHaveBeenCalledOnce();
  expect(wrapper.emitted("stop")).toHaveLength(1);
  wrapper.unmount();
});

test.each(["preparing", "saving"] as const)("%s 期间保留输入、发送和会话切换", async phase => {
  const input = studyProps();
  input.study.state.phase = phase;
  const wrapper = mount(AgentWorkspace, { props: input });
  expect(wrapper.get("textarea").attributes("disabled")).toBeUndefined();
  await wrapper.get('[aria-label="发送"]').trigger("click");
  await wrapper.get('[aria-label="新建会话"]').trigger("click");
  expect(wrapper.emitted("send")?.[0]).toEqual(["学习"]);
  expect(wrapper.emitted("newSession")).toHaveLength(1);
  wrapper.unmount();
  expect(input.study.cancel).toHaveBeenCalledOnce();
});

test("未回答的问题不单独触发整理，完成后可查详情、手动打开和撤销", async () => {
  const input = studyProps();
  input.session.messages[0].role = "user";
  const { study } = input;
  const wrapper = mount(AgentWorkspace, { props: input });
  expect(wrapper.get(".study-button").attributes("disabled")).toBeDefined();
  study.state.result = { path: "整理.md", changeId: "c", unchanged: false };
  study.state.calls = [{ stage: "generating", batch: 1, attempt: 1, system: "提示", input: "资料", output: "<img src=x>",
    inputTokens: null, outputTokens: 6, cacheReadTokens: 0, elapsedMs: 543, error: null }];
  await nextTick();
  expect(wrapper.emitted("action")).toBeUndefined();
  await wrapper.findAll("button").find(button => button.text() === "详情")!.trigger("click");
  const panel = wrapper.get('[aria-label="学习笔记详情"]');
  expect(panel.text()).toContain("缓存读取 0");
  expect(panel.text()).toContain("输入 —");
  expect(panel.find("img").exists()).toBe(false);
  expect(panel.text()).toContain("<img src=x>");
  await wrapper.findAll("button").find(button => button.text() === "打开笔记")!.trigger("click");
  expect(wrapper.emitted("action")?.[0]).toEqual(["note", "整理.md"]);
  await wrapper.findAll("button").find(button => button.text() === "撤销")!.trigger("click");
  expect(study.undo).toHaveBeenCalledOnce();
  wrapper.unmount();
});

test.each([["prepare", "重试整理"], ["save", "重试保存"], ["restart", "重新整理"], ["recreate", "重新创建"]] as const)("%s 仅显式点击后恢复", async (recovery, label) => {
  const input = studyProps();
  const { study } = input;
  study.state.error = "整理失败";
  study.state.recovery = recovery;
  const wrapper = mount(AgentWorkspace, { props: input });
  expect(study.retry).not.toHaveBeenCalled();
  await wrapper.findAll("button").find(button => button.text() === label)!.trigger("click");
  expect(study.retry).toHaveBeenCalledOnce();
  await wrapper.get('[aria-label="放弃整理"]').trigger("click");
  expect(study.cancel).toHaveBeenCalledOnce();
  wrapper.unmount();
});

test("用户和助手消息支持引用、创建分支、删除消息且显示已发送引用条", async () => {
  const input = studyProps();
  input.session.messages = [
    { id: "u1", role: "user", kind: "text", content: "讲讲红黑树", data: null },
    { id: "a1", role: "assistant", kind: "text", content: "**红黑树** 是自平衡二叉查找树。", data: null },
    {
      id: "u2",
      role: "user",
      kind: "text",
      content: "它的插入复杂度是多少？",
      data: { quote: { messageId: "a1", role: "assistant", excerpt: "红黑树 是自平衡二叉查找树。" } },
    },
  ];
  const wrapper = mount(AgentWorkspace, { props: input, attachTo: document.body });
  expect(wrapper.text()).toContain("学习 Agent：红黑树 是自平衡二叉查找树。");

  const triggers = wrapper.findAll('button[aria-label="更多消息操作"]');
  expect(triggers).toHaveLength(3);

  // 对助手消息点「引用这条消息」
  await triggers[1].trigger("click");
  Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
    .find(b => b.textContent?.includes("引用这条消息"))!.click();
  await nextTick();
  expect(wrapper.emitted("quote")?.[0]).toEqual([
    { messageId: "a1", role: "assistant", excerpt: "红黑树 是自平衡二叉查找树。" },
  ]);

  // 对用户消息点「创建分支」
  await triggers[0].trigger("click");
  Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
    .find(b => b.textContent?.includes("创建分支"))!.click();
  await nextTick();
  expect(wrapper.emitted("branch")).toEqual([["u1"]]);

  // 对第二条用户消息点「删除消息」并确认
  await triggers[2].trigger("click");
  Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
    .find(b => b.textContent?.includes("删除消息"))!.click();
  await nextTick();
  Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menu"] button'))
    .find(b => b.textContent?.includes("确认删除"))!.click();
  await nextTick();
  expect(wrapper.emitted("deleteMessage")).toEqual([["u2"]]);

  // 末尾用户消息与早期助手消息均提供行内「重新生成」按钮（不在菜单内）
  const regenButtons = wrapper.findAll('button[aria-label="重新生成"]');
  expect(regenButtons).toHaveLength(2);
  await regenButtons[1].trigger("click");
  expect(wrapper.emitted("regenerate")).toEqual([["u2"]]);

  wrapper.unmount();
  document.body.innerHTML = "";
});
