import { deleteAgentSession, deleteAgentMessage, branchAgentSession, quoteAgentMessage, clearAgentQuote, regenerateAgentMessage, agentState, openAgent, sendAgentMessage, selectAgentSession, stopAgent, showAgentChange, undoAgent, saveAgentMemory, adoptAgentCards } from "../services/stores/agentStore";
import { expandAgentScope } from "../domain/agentScope";
import { agentReviewFlow } from "../services/agentReview";
import { useAgentStudy } from "./useAgentStudy";
import { notes, activeNotePath } from "../services/stores/noteStore";
import type { AgentMessage } from "../domain/agent";
import { resolveError } from "../utils/errorMessage";
import { agentChildDetail, agentChildren, pasteAgentImages, removeAgentImage, resolveAgentCardConfirmation, dismissAgentCardDrafts } from "../services/stores/agentStore";

/** 工作区只将受控展示事件交给用例，不接触后端命令或全量应用状态。 */
export function useAgentFlow(options: { selectNote: (path: string) => Promise<void>; openSplit: () => void; showToast: (message: string) => void }) {
  /** 引用必须指向知识库索引中的笔记，不能用模型链接打开内部文件。 */
  async function openNote(path: string): Promise<void> {
    if (!notes.value.some(note => note.path === path)) throw new Error("引用的笔记不存在，请刷新或让 Agent 重新检索");
    await options.selectNote(path);
    if (activeNotePath.value === path) agentState.open = false;
  }
  /** 生成入口先固定真实笔记，再打开已有草稿生成与采纳流程。 */
  async function generate(path: string): Promise<void> { await openNote(path); if (activeNotePath.value === path) options.openSplit(); }
  /** 记忆建议只能追加到用户可见的长期记忆，不能替换隐藏状态。 */
  async function remember(content: string): Promise<void> { await saveAgentMemory([agentState.memory, content].filter(Boolean).join("\n")); }
  const actions: Record<string, (value: string) => Promise<void>> = { note: openNote, change: showAgentChange, generate, memory: remember };
  /** 注册表只接收已定义动作；未知动作显示错误而不解释为代码。 */
  async function action(name: string, value: string): Promise<void> {
    try { const handler = actions[name]; if (!handler) throw new Error("不支持的 Agent 动作"); await handler(value); }
    catch (error) { options.showToast(resolveError(error)); }
  }
  /** 消息身份绑定复习状态，切换笔记后可继续同一轮。 */
  function reviewFlow(message: AgentMessage) {
    const session = agentState.session!;
    let scope: string[] | null = session.selectedPaths;
    try {
      const selected = expandAgentScope(agentState.selectedPaths, notes.value);
      if (selected.length) {
        scope = scope.length ? scope.filter(path => selected.includes(path)) : selected;
        if (!scope.length) scope = null;
      }
    } catch { scope = null; }
    return agentReviewFlow(session.id, message, scope);
  }
  /** 停止失败保留任务状态供用户重试。 */
  async function stop(): Promise<void> { try { await stopAgent(); } catch (error) { agentState.error = resolveError(error); } }
  /** 创建分支并提示切换结果。 */
  async function branch(messageId: string): Promise<void> {
    if (await branchAgentSession(messageId)) options.showToast("已创建分支会话");
  }
  /** 删除单条消息后提示结果，笔记与卡片保持不变。 */
  async function removeMessage(messageId: string): Promise<void> {
    if (await deleteAgentMessage(messageId)) options.showToast("已删除消息");
  }
  return { study: useAgentStudy(options.showToast, path => action("note", path)), ...agentChildDetail, refreshChildren: agentChildren.refreshChildren, interruptChild: agentChildren.interruptChild, messageChild: agentChildren.messageChild, resumeGoal: agentChildren.resumeGoal, state: agentState, pasteImages: pasteAgentImages, removeImage: removeAgentImage, open: openAgent, send: sendAgentMessage, regenerate: regenerateAgentMessage, select: selectAgentSession, deleteSession: deleteAgentSession, quoteMessage: quoteAgentMessage, clearQuote: clearAgentQuote, branchSession: branch, deleteMessage: removeMessage, stop, action, reviewFlow, undo: undoAgent, saveMemory: saveAgentMemory,
    adopt: adoptAgentCards, dismissDrafts: dismissAgentCardDrafts, resolveCardConfirmation: resolveAgentCardConfirmation };
}
