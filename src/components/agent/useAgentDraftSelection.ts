import { computed, reactive, ref, watch } from "vue";
import type { AgentMessage, AgentSession } from "../../domain/agent";
import type { GeneratedCard } from "../../domain/generation";

/** 同一批的勾选和确认栏共享这些身份，纯对照项没有可采纳的身份。 */
export interface DraftSelection {
  action: "adopt";
  messageId: string;
  path: string;
  available: string[];
  selected: string[];
}

/** 每次更新历史时重新核对可选项，绝不把已采纳的卡片重复传回后端。 */
function selection(message: AgentMessage, choices?: Set<string>): DraftSelection {
  const cards = (message.data?.cards ?? []) as GeneratedCard[];
  const adopted = new Set((message.data?.adoptedIds ?? []) as string[]);
  const available = cards.map(card => card.draftId).filter(id => !adopted.has(id));
  return {
    action: "adopt", messageId: message.id, path: String(message.data?.path ?? ""), available,
    selected: choices ? available.filter(id => choices.has(id)) : available,
  };
}

/** 活跃批次紧贴输入框，历史批次只能从对应消息重新打开。切换会话时清空临时选择。 */
export function useAgentDraftSelection(session: () => AgentSession | null) {
  const choices = reactive(new Map<string, Set<string>>());
  const opened = ref<string>();
  const batches = computed(() => {
    const all = new Map<string, DraftSelection>();
    for (const message of session()?.messages ?? []) {
      if (message.kind === "drafts") all.set(message.id, selection(message, choices.get(message.id)));
    }
    return all;
  });
  const active = computed(() => {
    if (opened.value) {
      const batch = batches.value.get(opened.value);
      if (batch?.available.length) return batch;
    }
    const messages = session()?.messages ?? [];
    for (let i = messages.length - 1; i >= 0; i--) {
      const message = messages[i];
      if (message.role === "user") break;
      if (message.kind !== "drafts") continue;
      const batch = batches.value.get(message.id);
      if (batch?.available.length && message.data?.adoptionResolved !== true) return batch;
      break;
    }
    return undefined;
  });
  watch(() => session()?.id, () => { opened.value = undefined; choices.clear(); }, { flush: "sync" });

  /** 选中历史批次时切换确认目标，不触发保存。 */
  function choose(messageId: string, ids: string[]): void {
    choices.set(messageId, new Set(ids));
    opened.value = messageId;
  }
  /** 新一轮或已处理的批次不继续占用输入框上方的确认位。 */
  function closeSelection(): void {
    opened.value = undefined;
  }
  return { batches, active, choose, closeSelection };
}
