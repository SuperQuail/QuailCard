import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, expect, test, vi } from "vitest";
import { toolInspection } from "../../api/agent";
import type { AgentMessage, AgentToolInspection } from "../../domain/agent";
import AgentChildDetail from "./AgentChildDetail.vue";
import AgentSafeToolCalls from "./AgentSafeToolCalls.vue";

vi.mock("../../api/agent", () => ({ toolInspection: vi.fn() }));
const inspect = vi.mocked(toolInspection);
beforeEach(() => { inspect.mockReset(); });

/** 故意在摘要里混入协议值，确保正文只来自详情命令。 */
function message(overrides: Record<string, unknown> = {}): AgentMessage {
  return { id: "m", role: "assistant", kind: "tool_calls", content: "秘密正文", data: { rows: [{
    id: "row", name: "read_note", summary: "读取笔记", state: "ok", traceSessionId: "child",
    arguments: "秘密参数", result: "秘密结果", ...overrides,
  }] } };
}
/** 结果与发送内容刻意不同，禁止用工具结果填补缺失的实际请求。 */
function snapshot(overrides: Partial<AgentToolInspection> = {}): AgentToolInspection {
  return { arguments: { path: "现在" }, previousArguments: { path: "以前" },
    result: { ok: true, result: "<img src=x>", protocol: "秘密协议" }, sent: "压缩文本",
    delivery: "compressed", durationMs: 23, partialArguments: false, truncated: true,
    resultChars: 11, sentChars: 4, imageCount: 1, sentImageCount: 0,
    thumbnails: ["data:image/jpeg;base64,/9j/", "https://example.com/秘密", "data:image/svg+xml,秘密"], ...overrides };
}
/** 显式派发原生事件，避免依赖测试环境的折叠事件定时器。 */
async function expand(wrapper: ReturnType<typeof mount>) {
  const row = wrapper.get("details");
  (row.element as HTMLDetailsElement).open = true;
  await row.trigger("toggle");
  await flushPromises();
}
/** 使用可见文案定位，避免依赖按钮排列。 */
async function click(wrapper: ReturnType<typeof mount>, label: string) {
  await wrapper.findAll("button").find(button => button.text() === label)!.trigger("click");
}

/** 低频操作从当前行菜单进入，避免把隐藏按钮当作可直接点击的入口。 */
async function chooseMore(wrapper: ReturnType<typeof mount>, label: string) {
  await wrapper.get('button[aria-label="更多操作"]').trigger("click");
  await click(wrapper, label);
}

test("根记录展开才读取，切换三视图与参数比较不重复请求", async () => {
  inspect.mockResolvedValue(snapshot());
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message() } });
  expect(inspect).not.toHaveBeenCalled();
  await expand(wrapper);
  expect(inspect).toHaveBeenCalledWith("child", "child", "row");
  expect(wrapper.get("pre").text()).toContain("现在");
  expect(wrapper.findAll('[role="tab"]').map(item => item.text())).toEqual(["参数", "结果", "发给 AI"]);
  expect(wrapper.find('input[type="search"]').exists()).toBe(false);
  expect(wrapper.text()).not.toContain("压缩后发送");
  expect(wrapper.text()).not.toContain("11 字符");
  expect(wrapper.text()).toContain("23 ms");
  await chooseMore(wrapper, "与上次同名工具比较");
  expect(wrapper.get("pre").text()).toContain("以前");
  await click(wrapper, "结果");
  expect(wrapper.get("pre").text()).toContain("<img src=x>");
  expect(wrapper.findAll("img")).toHaveLength(1);
  expect(wrapper.text()).toContain("11 字符");
  expect(wrapper.text()).toContain("展示内容已截断");
  expect(wrapper.text()).not.toContain("压缩后发送");
  expect(wrapper.html()).not.toContain("秘密");
  await click(wrapper, "发给 AI");
  expect(wrapper.get("pre").text()).toBe("压缩文本");
  expect(wrapper.text()).toContain("压缩后发送");
  expect(wrapper.text()).toContain("4 字符");
  expect(wrapper.text()).not.toContain("11 字符");
  expect(wrapper.find("img").exists()).toBe(false);
  expect(inspect).toHaveBeenCalledTimes(1);
  wrapper.unmount();
});

test("旧版单卡分页显示简短摘要，各页只显示自己的提示", async () => {
  const fields = { "输入·偏移": "12", "输入·上限": "1", "结果偏移": "12", "下一偏移": "13", "总数": "33", "结果上限": "1", "结果已截断": "是" };
  const record = message({ name: "list_cards", summary: "工具执行完成",
    details: Object.entries(fields).map(([label, value]) => ({ label, value })) });
  inspect.mockResolvedValue(snapshot({ arguments: { limit: 1, offset: 12 }, partialArguments: true,
    previousArguments: undefined, durationMs: undefined, delivery: "unknown", sent: undefined, sentChars: 0,
    resultChars: 779, result: { ok: true, result: { offset: 12, nextOffset: 13, truncated: true } } }));
  const wrapper = mount(AgentSafeToolCalls, { props: { message: record } });
  expect(wrapper.get(".summary-title").text()).toBe("已读取第 13 张卡片");
  expect(wrapper.get(".summary-meta").text()).toBe("共 33 张");
  expect(wrapper.get("summary").text()).not.toContain("工具执行完成");
  expect(wrapper.find("dl").exists()).toBe(false);
  await expand(wrapper);
  expect(wrapper.get("pre").text()).toContain('"offset": 12');
  expect(wrapper.text()).toContain("只保留了部分参数");
  for (const noise of ["输入·偏移", "发送历史", "0 字符", "779 字符", "无可比较", "已截断"]) expect(wrapper.text()).not.toContain(noise);
  await wrapper.get('button[aria-label="更多操作"]').trigger("click");
  expect(wrapper.text()).not.toContain("与上次同名工具比较");
  await click(wrapper, "查看摘要字段");
  expect(wrapper.findAll("dd")).toHaveLength(7);
  await wrapper.get('[role="tab"][aria-selected="true"]').trigger("keydown", { key: "ArrowRight" });
  expect(wrapper.find("dl").exists()).toBe(false);
  expect(wrapper.text()).toContain("779 字符");
  expect(wrapper.text()).toContain("还有下一页");
  expect(wrapper.text()).not.toContain("已截断");
  expect(wrapper.text()).not.toContain("部分参数");
  await click(wrapper, "发给 AI");
  expect(wrapper.text()).toContain("缺少发送历史依据");
  expect(wrapper.text()).not.toContain("0 字符");
  expect(wrapper.find("pre").exists()).toBe(false);
  expect(inspect).toHaveBeenCalledTimes(1);
  wrapper.unmount();
});

test("组内按需加载选中的调用，追加消息与旧请求都不能切走当前页", async () => {
  let finish!: (value: AgentToolInspection) => void;
  inspect.mockImplementationOnce(() => new Promise<AgentToolInspection>(resolve => { finish = resolve; }))
    .mockImplementation(async (_root, _target, rowId) => snapshot({ arguments: rowId }));
  const first = message({ id: "first" });
  const second = { ...message({ id: "second" }), id: "m2" };
  const third = { ...message({ id: "third" }), id: "m3" };
  const session = { id: "child", formatVersion: 1, title: "子任务", updatedAt: 0, summary: "", selectedPaths: [], messages: [first, second] };
  const wrapper = mount(AgentChildDetail, { props: {
    id: "child", rootId: "root", session, run: null, loading: false, error: "", children: [],
  } });
  expect(wrapper.findAll("summary")).toHaveLength(1);
  expect(wrapper.find("select").exists()).toBe(false);
  expect(inspect).not.toHaveBeenCalled();
  await expand(wrapper);
  expect(inspect).toHaveBeenCalledTimes(1);
  expect(inspect).toHaveBeenCalledWith("root", "child", "second");
  await wrapper.get('[aria-label="上一次调用"]').trigger("click");
  await flushPromises();
  expect(inspect).toHaveBeenLastCalledWith("root", "child", "first");
  await wrapper.setProps({ session: { ...session, messages: [first, second, third] } });
  finish(snapshot({ arguments: "迟到的第二条" }));
  await flushPromises();
  expect(wrapper.get("pre").text()).toBe("first");
  expect(wrapper.get("summary").text()).toContain("3 次调用");
  expect(inspect).toHaveBeenCalledTimes(2);
  await wrapper.get("select").setValue("2");
  await flushPromises();
  expect(wrapper.get("pre").text()).toBe("third");
  expect(inspect).toHaveBeenCalledTimes(3);
  wrapper.unmount();
});

test("全屏沿用当前视图，Esc 返回原位且不重复请求", async () => {
  inspect.mockResolvedValue(snapshot());
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message() }, attachTo: document.body });
  try {
    await expand(wrapper);
    await click(wrapper, "发给 AI");
    await chooseMore(wrapper, "全屏");
    const panel = document.querySelector<HTMLElement>('[role="dialog"][aria-label="工具调用详情"]')!;
    expect(panel.querySelector("pre")?.textContent).toBe("压缩文本");
    panel.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await flushPromises();
    expect(wrapper.get("pre").text()).toBe("压缩文本");
    expect(wrapper.get('[role="tab"][aria-selected="true"]').text()).toBe("发给 AI");
    expect(inspect).toHaveBeenCalledTimes(1);
  } finally { wrapper.unmount(); }
});

test("工具压缩后的实际业务信封保留摘要和修复提示，生成结果也保留平铺字段", async () => {
  inspect.mockResolvedValue(snapshot({ result: { ok: true, generated: 8, accepted: true },
    sent: { ok: true, compressed: true, excerpt: "第一行…最后一行", hint: "请分段读取" } }));
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message() } });
  await expand(wrapper);
  await click(wrapper, "结果");
  expect(wrapper.get("pre").text()).toContain('"generated": 8');
  await click(wrapper, "发给 AI");
  expect(wrapper.get("pre").text()).toContain("第一行…最后一行");
  expect(wrapper.get("pre").text()).toContain("请分段读取");
  expect(wrapper.get("pre").text()).not.toContain("generated");
  wrapper.unmount();
});

test("子任务失败自动展开，透传根身份，错误安全可重试", async () => {
  inspect.mockRejectedValueOnce(new Error("秘密异常")).mockResolvedValue(snapshot());
  const wrapper = mount(AgentChildDetail, { props: {
    id: "child", rootId: "root", run: null, loading: false, error: "", children: [],
    session: { id: "child", formatVersion: 1, title: "历史", updatedAt: 0, summary: "", selectedPaths: [],
      messages: [message({ state: "error" })] },
  } });
  await flushPromises();
  expect(inspect).toHaveBeenCalledWith("root", "child", "row");
  expect(wrapper.text()).toContain("工具详情加载失败");
  expect(wrapper.text()).not.toContain("秘密");
  await click(wrapper, "重试");
  await flushPromises();
  expect(wrapper.get("pre").text()).toContain("<img src=x>");
  wrapper.unmount();
});

test("旧记录仅显示安全摘要，未知发送历史不推测内容", async () => {
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message({ traceSessionId: undefined }) } });
  await expand(wrapper);
  expect(inspect).not.toHaveBeenCalled();
  expect(wrapper.text()).toContain("仅提供安全摘要");
  inspect.mockResolvedValue(snapshot({ delivery: "unknown", sent: "秘密推测" }));
  await wrapper.setProps({ message: message() });
  await expand(wrapper);
  await click(wrapper, "发给 AI");
  expect(wrapper.text()).toContain("缺少发送历史依据");
  expect(wrapper.text()).not.toContain("秘密");
  wrapper.unmount();
});

test("运行完成和发送状态变化各刷新一次，迟到的运行快照不能覆盖新内容", async () => {
  let finish!: (value: AgentToolInspection) => void;
  inspect.mockImplementationOnce(() => new Promise<AgentToolInspection>(resolve => { finish = resolve; })).mockResolvedValue(snapshot());
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message({ state: "running", delivery: "pending" }) } });
  await expand(wrapper);
  await wrapper.setProps({ message: message({ delivery: "pending" }) });
  await flushPromises();
  await wrapper.setProps({ message: message({ delivery: "compressed" }) });
  await flushPromises();
  finish(snapshot({ arguments: "过期" }));
  await flushPromises();
  expect(inspect).toHaveBeenCalledTimes(3);
  expect(wrapper.text()).toContain("现在");
  expect(wrapper.text()).not.toContain("过期");
  wrapper.unmount();
});

test("切换到同一行号的另一会话后，迟到的旧详情不会串入", async () => {
  let finish!: (value: AgentToolInspection) => void;
  inspect.mockImplementationOnce(() => new Promise<AgentToolInspection>(resolve => { finish = resolve; }))
    .mockResolvedValue(snapshot());
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message() } });
  await expand(wrapper);
  await wrapper.setProps({ message: message({ traceSessionId: "other" }) });
  expect(wrapper.get("details").attributes("open")).toBeUndefined();
  await expand(wrapper);
  finish(snapshot({ arguments: "旧会话" }));
  await flushPromises();
  expect(inspect).toHaveBeenLastCalledWith("other", "other", "row");
  expect(wrapper.text()).not.toContain("旧会话");
  await chooseMore(wrapper, "原文");
  expect(wrapper.get("pre").text()).toBe('{"path":"现在"}');
  wrapper.unmount();
});

test("长文本分段展示，搜索覆盖当前段以外的全文", async () => {
  inspect.mockResolvedValue(snapshot({ arguments: "x".repeat(12000) + "末尾" }));
  const wrapper = mount(AgentSafeToolCalls, { props: { message: message() } });
  await expand(wrapper);
  expect(wrapper.get("pre").text()).not.toContain("末尾");
  expect(wrapper.find("input").exists()).toBe(false);
  await wrapper.get('button[aria-label="搜索全文"]').trigger("click");
  await wrapper.get("input").setValue("末尾");
  expect(wrapper.get("mark").text()).toBe("末尾");
  await wrapper.get("input").trigger("keydown", { key: "Escape" });
  expect(wrapper.find("input").exists()).toBe(false);
  expect(wrapper.find("mark").exists()).toBe(false);
  wrapper.unmount();
});
