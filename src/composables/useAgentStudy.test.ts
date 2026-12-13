import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, type EffectScope } from "vue";
import { flushPromises } from "@vue/test-utils";
import type { AgentSession, AgentChange } from "../domain/agent";
import type { LearningState } from "../domain/agentLearning";
import { useAgentStudy, type AgentStudyFlow } from "./useAgentStudy";
import { agentState as agent } from "../services/stores/agentStore";
import * as progress from "../api/agentLearning";
import * as notesApi from "../api/agentStudy";
import { vaultPath } from "../services/stores/vaultStore";
import { providers, activeProviderId } from "../services/stores/providerStore";
import { notes } from "../services/stores/noteStore";
import { compactContext } from "../api/agentContext";
import { coordinateAgentWrite, undoAgentChange } from "../services/agentFiles";

vi.mock("../api/backend", () => ({ isTauri: () => true }));
vi.mock("../api/agentLearning", () => ({ learningState: vi.fn(), recordLearningWord: vi.fn() }));
vi.mock("../api/agentStudy", () => ({ listenStudyProgress: vi.fn(), prepareStudyNote: vi.fn(), saveStudyNote: vi.fn(), cancelStudyNote: vi.fn(), translateSelection: vi.fn() }));
vi.mock("../api/agentContext", () => ({ compactContext: vi.fn() }));
vi.mock("../services/stores/agentStore", async () => ({ agentState: (await import("vue")).reactive({}) }));
vi.mock("../services/stores/vaultStore", async () => ({ vaultPath: (await import("vue")).ref("demo") }));
vi.mock("../services/stores/providerStore", async () => ({ providers: (await import("vue")).ref([{ id: "p", model: "one" }]), activeProviderId: (await import("vue")).ref("p") }));
vi.mock("../services/stores/noteStore", async () => ({
  notes: (await import("vue")).ref([{ path: "课文/语法.md" }, { path: "其他.md" }]),
  notePersistence: { flushAll: vi.fn() },
}));
vi.mock("../services/agentReview", () => ({ agentReviewsBusy: () => false }));
vi.mock("../services/agentFiles", () => ({ coordinateAgentWrite: vi.fn(), undoAgentChange: vi.fn() }));

const draft = { id: "draft", path: "学习笔记/语法.md", unchanged: false };
const learning: LearningState = { enabled: true, trackWords: true, records: [], recentTopics: [], summary: "" };
/** 模拟有学习内容的完整会话，不需要实际供应商和知识库。 */
function session(id: string): AgentSession {
  return { formatVersion: 1, id, title: "语法", selectedPaths: [], summary: "", updatedAt: 1,
    messages: [{ id: "a", role: "assistant", kind: "text", content: "过去式", data: null }] };
}
let scope: EffectScope;
let flow: AgentStudyFlow;
beforeEach(async () => {
  vi.resetAllMocks();
  activeProviderId.value = "p";
  providers.value[0].model = "one";
  vaultPath.value = "demo";
  notes.value = notes.value.slice(0, 2);
  vi.mocked(notesApi.listenStudyProgress).mockImplementation(async () => vi.fn<() => void>());
  Object.assign(agent, { open: true, session: session("first"), selectedPaths: ["课文/"], draft: "不要丢失的草稿", loading: false, sending: false });
  vi.mocked(progress.learningState).mockResolvedValue(learning);
  vi.mocked(notesApi.cancelStudyNote).mockResolvedValue();
  vi.mocked(notesApi.prepareStudyNote).mockResolvedValue(draft);
  vi.mocked(notesApi.saveStudyNote).mockResolvedValue({ path: draft.path, id: "change" } as AgentChange);
  vi.mocked(coordinateAgentWrite).mockImplementation(async action => action());
  scope = effectScope();
  flow = scope.run(() => useAgentStudy(vi.fn()))!;
  await flushPromises();
});
afterEach(() => scope.stop());

test("笔记写入走协调队列，可撤销且不改草稿、聊天历史和目录标签", async () => {
  await flow.generate();
  expect(notesApi.prepareStudyNote).toHaveBeenCalledWith("first", "p", ["课文/语法.md"], expect.any(String));
  expect(coordinateAgentWrite).toHaveBeenCalledOnce();
  expect(notesApi.saveStudyNote).toHaveBeenCalledWith("draft");
  expect(flow.state.result?.path).toBe(draft.path);
  expect(agent.draft).toBe("不要丢失的草稿");
  expect(agent.session?.messages).toHaveLength(1);
  expect(agent.selectedPaths).toEqual(["课文/"]);
  await flow.undo();
  expect(undoAgentChange).toHaveBeenCalledWith("change");
  expect(flow.state.result).toBeNull();
});

test("重复整理无新增时直接打开原笔记，不再写盘", async () => {
  const open = vi.fn<() => Promise<void>>().mockResolvedValue();
  flow = scope.run(() => useAgentStudy(vi.fn(), open))!;
  vi.mocked(notesApi.prepareStudyNote).mockResolvedValue({ ...draft, unchanged: true });
  await flow.generate();
  expect(open).toHaveBeenCalledWith(draft.path);
  expect(coordinateAgentWrite).not.toHaveBeenCalled();
  expect(flow.state.result).toEqual({ path: draft.path, changeId: "", unchanged: true });
});

test.each(["cancel", "session", "scope", "close"])("%s 会丢弃并清理迟到草稿，不能写入或污染新会话", async reason => {
  let finish!: (value: typeof draft) => void;
  vi.mocked(notesApi.prepareStudyNote).mockReturnValue(new Promise(resolve => { finish = resolve; }));
  const pending = flow.generate();
  await flushPromises();
  expect(flow.state.phase).toBe("preparing");
  if (reason === "cancel") flow.cancel();
  if (reason === "session") agent.session = session("another");
  if (reason === "scope") agent.selectedPaths = ["其他.md"];
  if (reason === "close") agent.open = false;
  finish(draft);
  await pending;
  expect(notesApi.cancelStudyNote).toHaveBeenCalledWith("draft");
  expect(notesApi.saveStudyNote).not.toHaveBeenCalled();
  expect(flow.state.result).toBeNull();
  expect(flow.state.phase).toBe("idle");
});

test("选区翻译仅提交选区，压缩完成时不覆盖后打开的会话", async () => {
  vi.mocked(notesApi.translateSelection).mockResolvedValue("译文");
  expect(await flow.translate("one line")).toBe("译文");
  expect(notesApi.translateSelection).toHaveBeenCalledWith("p", "one line");
  vi.mocked(compactContext).mockResolvedValue(session("first"));
  const pending = flow.compact();
  agent.session = session("second");
  await pending;
  expect(agent.session.id).toBe("second");
  expect(flow.state.compacting).toBe(false);
});

test("恢复会话同步设置范围时只查最终选择，关闭记忆不产生查词记录", async () => {
  vi.mocked(progress.learningState).mockClear().mockResolvedValue({ ...learning, enabled: false });
  agent.session = session("second");
  agent.selectedPaths = [];
  agent.selectedPaths = ["其他.md"];
  await flushPromises();
  expect(progress.learningState).toHaveBeenCalledTimes(1);
  expect(progress.learningState).toHaveBeenCalledWith(["其他.md"]);
  await flow.lookup("test");
  expect(progress.recordLearningWord).not.toHaveBeenCalled();
});

/** 模拟脱敏的实际调用，零值与缺失统计都应原样保留。 */
function eventFor(requestId: string): notesApi.StudyProgress {
  return { requestId, sessionId: "first", stage: "generating", completed: 1, total: 4, estimatedInput: 50000,
    dialogues: 40, reviews: 8, words: 3, model: "one", call: { stage: "generating", batch: 1, attempt: 1,
      system: "规则", input: "问题", output: "内容", elapsedMs: 100, error: null, inputTokens: 42, outputTokens: null, cacheReadTokens: 0 } };
}

test("监听注册完成前不准备，注册中取消后立即退订", async () => {
  const stop = vi.fn();
  let registered!: (stop: () => void) => void;
  vi.mocked(notesApi.listenStudyProgress).mockReturnValueOnce(new Promise(resolve => { registered = resolve; }));
  const pending = flow.generate();
  await flushPromises();
  expect(notesApi.prepareStudyNote).not.toHaveBeenCalled();
  flow.cancel();
  registered(stop);
  await pending;
  expect(stop).toHaveBeenCalledOnce();
  expect(notesApi.prepareStudyNote).not.toHaveBeenCalled();
});

test("聊天中只接收匹配快照的进度，准备重试复用身份，不重复记账", async () => {
  agent.sending = true;
  const stop = vi.fn();
  vi.mocked(notesApi.listenStudyProgress).mockResolvedValueOnce(stop);
  vi.mocked(notesApi.prepareStudyNote).mockImplementationOnce(async (_, __, ___, id) => {
    const receive = vi.mocked(notesApi.listenStudyProgress).mock.calls[0][0];
    const event = eventFor(id!);
    receive({ ...event, sessionId: "other" });
    receive({ ...event, requestId: "other" });
    expect(flow.state.progress).toBeNull();
    receive(event);
    receive({ ...event, stage: "retrying", call: null });
    throw new Error("网络异常");
  });
  await Promise.all([flow.generate(), flow.generate()]);
  expect(stop).toHaveBeenCalledOnce();
  expect(flow.state.recovery).toBe("prepare");
  expect(flow.state.progress?.stage).toBe("retrying");
  expect(notesApi.cancelStudyNote).not.toHaveBeenCalled();
  agent.session = { ...session("first"), messages: [...session("first").messages, ...session("new").messages] };
  const first = vi.mocked(notesApi.prepareStudyNote).mock.calls[0];
  await Promise.all([flow.retry(), flow.retry()]);
  expect(vi.mocked(notesApi.prepareStudyNote).mock.calls).toEqual([first, first]);
  vi.mocked(notesApi.listenStudyProgress).mock.calls[0][0](eventFor(first[3]!));
  expect(flow.state.calls).toHaveLength(1);
  expect(notesApi.saveStudyNote).toHaveBeenCalledOnce();
  expect(agent.sending).toBe(true);
});

test("保存失败只重试协调写，放弃失败草稿通知后台释放", async () => {
  vi.mocked(notesApi.saveStudyNote).mockRejectedValue(new Error("空间不足"));
  await flow.generate();
  expect(flow.state.recovery).toBe("save");
  await flow.retry();
  expect(notesApi.prepareStudyNote).toHaveBeenCalledOnce();
  expect(coordinateAgentWrite).toHaveBeenCalledTimes(2);
  expect(vi.mocked(notesApi.saveStudyNote).mock.calls).toEqual([["draft"], ["draft"]]);
  flow.cancel();
  expect(notesApi.cancelStudyNote).toHaveBeenCalledWith("draft");
  expect(flow.state.recovery).toBeNull();
});

test("无可整理内容时不锁住新一轮，过期草稿重新准备而不重复提交", async () => {
  vi.mocked(notesApi.prepareStudyNote).mockRejectedValueOnce({ code: "AGENT_STUDY_EMPTY" });
  await flow.generate();
  expect(flow.state.recovery).toBeNull();
  vi.mocked(notesApi.saveStudyNote).mockRejectedValueOnce({ code: "AGENT_STUDY_CANCELLED" });
  await flow.generate();
  expect(flow.state.recovery).toBe("restart");
  await flow.retry();
  expect(notesApi.prepareStudyNote).toHaveBeenCalledTimes(3);
  expect(notesApi.saveStudyNote).toHaveBeenCalledTimes(2);
  expect(flow.state.result?.changeId).toBe("change");
});

test("排队写入时切换会话，协调回调不得再提交旧草稿", async () => {
  let write!: () => Promise<void>;
  let finish!: () => void;
  vi.mocked(coordinateAgentWrite).mockImplementationOnce(action => {
    write = action;
    return new Promise<void>(resolve => { finish = resolve; });
  });
  const pending = flow.generate();
  await flushPromises();
  expect(flow.state.phase).toBe("saving");
  agent.session = session("next");
  await write();
  finish();
  await pending;
  expect(notesApi.cancelStudyNote).toHaveBeenCalledWith("draft");
  expect(notesApi.saveStudyNote).not.toHaveBeenCalled();
  expect(flow.state.phase).toBe("idle");
});

test("保存已发出时关闭工作区，迟到的成功不能替换下一轮结果", async () => {
  let finish!: (value: AgentChange) => void;
  vi.mocked(notesApi.saveStudyNote).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  const pending = flow.generate();
  await flushPromises();
  agent.open = false;
  agent.open = true;
  await flow.generate();
  finish({ id: "old", path: "旧.md" } as AgentChange);
  await pending;
  expect(flow.state.result?.changeId).toBe("change");
});

test("保存后重扫失败仍可撤销，不能重复保存", async () => {
  vi.mocked(coordinateAgentWrite).mockImplementationOnce(async action => { await action(); throw new Error("刷新失败"); });
  await flow.generate();
  await flow.retry();
  expect(flow.state.result?.changeId).toBe("change");
  expect(flow.state.recovery).toBeNull();
  expect(notesApi.saveStudyNote).toHaveBeenCalledOnce();
});

test.each(["AGENT_STUDY_MISSING", "AGENT_NOTE_CONFLICT"])("%s 要求显式操作并重新分配身份", async code => {
  vi.mocked(notesApi.prepareStudyNote).mockRejectedValueOnce({ code });
  await flow.generate();
  await flow.generate();
  const missing = code === "AGENT_STUDY_MISSING";
  expect(flow.state.recovery).toBe(missing ? "recreate" : "restart");
  expect(notesApi.prepareStudyNote).toHaveBeenCalledOnce();
  await flow.retry();
  const [first, second] = vi.mocked(notesApi.prepareStudyNote).mock.calls;
  expect(second[3]).not.toBe(first[3]);
  expect(second[4]).toBe(missing ? true : undefined);
});

test.each(["provider", "model", "vault", "directory", "dispose"])("%s 变化后退订并隔离迟到错误", async reason => {
  const stop = vi.fn();
  vi.mocked(notesApi.listenStudyProgress).mockResolvedValueOnce(stop);
  let fail!: (error: Error) => void;
  vi.mocked(notesApi.prepareStudyNote).mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
  const pending = flow.generate();
  await flushPromises();
  const id = vi.mocked(notesApi.prepareStudyNote).mock.calls[0][3]!;
  if (reason === "provider") activeProviderId.value = "other";
  if (reason === "model") providers.value[0].model = "two";
  if (reason === "vault") vaultPath.value = "other";
  if (reason === "directory") notes.value.push({ ...notes.value[0], path: "课文/新.md" });
  if (reason === "dispose") scope.stop();
  expect(stop).toHaveBeenCalledOnce();
  expect(notesApi.cancelStudyNote).toHaveBeenCalledWith(id);
  vi.mocked(notesApi.listenStudyProgress).mock.calls[0][0](eventFor(id));
  fail(new Error("旧错误"));
  await pending;
  expect(flow.state.error).toBe("");
  expect(flow.state.calls).toEqual([]);
  expect(flow.state.recovery).toBeNull();
});
