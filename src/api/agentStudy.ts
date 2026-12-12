import { invoke } from "@tauri-apps/api/core";
import type { AgentChange } from "../domain/agent";

export interface StudyDraft {
  id: string;
  path: string;
  unchanged: boolean;
}

/** 仅发送选区，不追加聊天历史。 */
export async function translateSelection(providerId: string, text: string): Promise<string> {
  return invoke("agent_translate_selection", { providerId, text });
}

/** 可传 crypto.randomUUID() 以便生成期间取消。unchanged 时直接打开 path，无需提交。 */
export async function prepareStudyNote(sessionId: string, providerId: string, selectedPaths: string[], requestId?: string): Promise<StudyDraft> {
  const tzOffsetMinutes = -new Date().getTimezoneOffset();
  return invoke("agent_prepare_study_note", { sessionId, providerId, selectedPaths, tzOffsetMinutes, requestId: requestId ?? null });
}

/** 在 coordinateAgentWrite 内提交一次性草稿。 */
export async function saveStudyNote(id: string): Promise<AgentChange> {
  return invoke("agent_save_study_note", { id });
}

/** 放弃尚未提交的内存草稿，可重复调用。 */
export async function cancelStudyNote(id: string): Promise<void> {
  return invoke("agent_cancel_study_note", { id });
}
