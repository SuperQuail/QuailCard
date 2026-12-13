import { mount } from "@vue/test-utils";
import { expect, test, vi } from "vitest";
import type { AgentMessage, AgentRun, AgentSession } from "../../domain/agent";
import AgentWorkspace from "./AgentWorkspace.vue";

const panel = 'footer [aria-label="确认卡片操作"]';
const composer = 'textarea[aria-label="给 Agent 发消息"]';

/** 只让公开的可选草稿参与选择，对照项与已入库的身份必须排除。 */
function drafts(id = "batch", resolved = false): AgentMessage {
  return { id, kind: "drafts", role: "assistant", content: "生成卡片草稿", data: {
    path: `${id}.md`, cards: ["done", "q1", "q2"].map(draftId => ({
      draftId, kind: "qa", fields: { front: `${draftId} 选哪项？\nA. 甲\nB. 乙`, back: "甲" },
    })), adoptedIds: ["done"], adoptionResolved: resolved,
  } };
}

/** 固定对话中的草稿，避免接口或测试用例互相污染。 */
function session(messages: AgentMessage[], id = "s"): AgentSession {
  return { id, formatVersion: 1, messages, title: "学习", summary: "", updatedAt: 0, selectedPaths: [] };
}

/** 预览仅由当前任务的快照携带，撤销与编辑器保存不经由这个入口。 */
function removal(action: "trash" | "permanent" = "trash"): AgentRun {
  return { id: "run", state: "running", sessionId: "s", sequence: 1, text: "", phase: "等待确认", reasoning: "", reasoningMessageId: "",
    pendingWrite: null, pendingWriteId: null, error: null,
    pendingCardConfirmation: { operationId: "action-one", path: "题目.md", action, count: 2, totalChanges: 3, titles: ["第一题", "<img src=x>"] } };
}

/** 在真实工作区检查确认栏与编辑框的相对位置、事件和键盘行为。 */
function workspace(messages: AgentMessage[], run: AgentRun | null = null) {
  return mount(AgentWorkspace, { props: {
    session: session(messages), sessions: [], run, draft: "未发送的补充", selectedPaths: [], providerId: "", providers: [],
    notes: [], memory: "", error: "", loading: false, sending: !!run, aiGrading: false, reviewFlow: vi.fn(),
  }, global: { stubs: { VirtualScrollbar: true, PhoneticAudio: true } } });
}

test("最新一批自动在输入框上方确认，勾选只更新数量，点击才提交当前批次", async () => {
  const wrapper = workspace([drafts("old"), drafts()]);
  const decision = wrapper.get(panel);
  expect(wrapper.findAll(panel)).toHaveLength(1);
  expect(decision.element.compareDocumentPosition(wrapper.get(composer).element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(decision.text()).toContain("batch.md");
  expect(decision.text()).toContain("已选 2 / 2");
  const batch = wrapper.get("[data-active-drafts]");
  expect(batch.get('input[value="done"]').attributes("disabled")).toBeDefined();
  await batch.get("button").trigger("click");
  expect(decision.get(".primary-btn").attributes("disabled")).toBeDefined();
  await batch.get('input[value="q2"]').setValue(true);
  expect(decision.text()).toContain("采纳 1 张");
  expect(wrapper.emitted("adopt")).toBeUndefined();
  await decision.get(".primary-btn").trigger("click");
  expect(wrapper.emitted("adopt")).toEqual([["batch", ["q2"]]]);
  const result = drafts("batch", true);
  result.data!.adoptedIds = ["done", "q2"];
  await wrapper.setProps({ session: session([drafts("old"), result]) });
  expect(wrapper.find(panel).exists()).toBe(false);
  expect((wrapper.get(composer).element as HTMLTextAreaElement).value).toBe("未发送的补充");
  wrapper.unmount();
});

test("暂不采纳不写卡，允许从原消息重新选择，切换会话不沿用选择", async () => {
  const wrapper = workspace([drafts()]);
  await wrapper.get('input[value="q1"]').setValue(false);
  await wrapper.get(`${panel} .ghost-btn`).trigger("click");
  expect(wrapper.emitted("dismissDrafts")).toEqual([["batch"]]);
  expect(wrapper.emitted("adopt")).toBeUndefined();
  await wrapper.setProps({ session: session([drafts("batch", true)]) });
  expect(wrapper.find(panel).exists()).toBe(false);
  await wrapper.get('[aria-label="Agent 生成的卡片草稿"] button').trigger("click");
  expect(wrapper.get(panel).text()).toContain("已选 1 / 2");
  await wrapper.setProps({ session: session([drafts()], "different") });
  expect(wrapper.get(panel).text()).toContain("已选 2 / 2");
  wrapper.unmount();
});

test("回收站显示批次影响和题目，回车不批准，取消仅拒绝当前操作", async () => {
  const wrapper = workspace([drafts()], removal());
  const decision = wrapper.get(panel);
  expect(decision.text()).toContain("将 2 张卡片移入回收站");
  expect(decision.text()).toContain("共 3 项改动");
  expect(decision.text()).toContain("第一题");
  expect(decision.find("img").exists()).toBe(false);
  expect(decision.text()).not.toContain("采纳");
  await wrapper.get(composer).trigger("keydown", { key: "Enter" });
  expect(wrapper.emitted("resolveCardConfirmation")).toBeUndefined();
  await wrapper.get(composer).trigger("keydown", { key: "Escape" });
  expect(wrapper.emitted("resolveCardConfirmation")).toEqual([["run", "action-one", false]]);
  expect(wrapper.emitted("send")).toBeUndefined();
  expect(wrapper.emitted("adopt")).toBeUndefined();
  wrapper.unmount();
});

test("永久删除独立警示，决定绑定操作，旧任务和普通写入没有确认权限", async () => {
  const run = removal("permanent");
  const wrapper = workspace([], run);
  expect(wrapper.get(panel).text()).toContain("无法撤销");
  await wrapper.get(`${panel} .primary-btn`).trigger("click");
  expect(wrapper.emitted("resolveCardConfirmation")).toEqual([["run", "action-one", true]]);
  await wrapper.setProps({ answeringCardOperation: "action-one" });
  expect(wrapper.get(`${panel} .primary-btn`).attributes("disabled")).toBeDefined();
  await wrapper.setProps({ run: { ...run, sessionId: "other" } });
  expect(wrapper.find(panel).exists()).toBe(false);
  await wrapper.setProps({ run: { ...run, pendingCardConfirmation: null, pendingWrite: "题目.md", pendingWriteId: "action-one" } });
  expect(wrapper.find(panel).exists()).toBe(false);
  await wrapper.setProps({ run: { ...run, state: "completed" }, sending: false });
  expect(wrapper.find(panel).exists()).toBe(false);
  wrapper.unmount();
});
