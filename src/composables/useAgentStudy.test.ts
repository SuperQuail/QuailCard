import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, type EffectScope } from "vue";
import { flushPromises } from "@vue/test-utils";
import type { AgentSession, AgentChange } from "../domain/agent";
import type { LearningState } from "../domain/agentLearning";
import { useAgentStudy, type AgentStudyFlow } from "./useAgentStudy";
import { agentState as agent } from "../services/stores/agentStore";
import * as progress from "../api/agentLearning";
import * as notesApi from "../api/agentStudy";
import { compactContext } from "../api/agentContext";
import { coordinateAgentWrite, undoAgentChange } from "../services/agentFiles";

vi.mock("../api/backend", () => ({ isTauri: () => true }));
vi.mock("../api/agentLearning", () => ({ learningState: vi.fn(), recordLearningWord: vi.fn() }));
vi.mock("../api/agentStudy", () => ({ prepareStudyNote: vi.fn(), saveStudyNote: vi.fn(), cancelStudyNote: vi.fn(), translateSelection: vi.fn() }));
vi.mock("../api/agentContext", () => ({ compactContext: vi.fn() }));
vi.mock("../services/stores/agentStore", async () => ({ agentState: (await import("vue")).reactive({}) }));
vi.mock("../services/stores/providerStore", async () => ({ activeProviderId: (await import("vue")).ref("p") }));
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

test("重复整理未变化时只给出打开入口", async () => {
  vi.mocked(notesApi.prepareStudyNote).mockResolvedValue({ ...draft, unchanged: true });
  await flow.generate();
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
