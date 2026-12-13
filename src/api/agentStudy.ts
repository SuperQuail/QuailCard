import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AgentChange } from "../domain/agent";
import type { StudyDraft, StudyProgress } from "../domain/agentStudy";
export type { StudyDraft, StudyProgress, StudyCall } from "../domain/agentStudy";

/** 仅订阅当前窗口，等待注册成功后调用方才能启动准备命令。 */
export function listenStudyProgress(receive: (event: StudyProgress) => void): Promise<() => void> {
  return getCurrentWindow().listen<StudyProgress>("agent-study-progress", event => receive(event.payload));
}

/** 仅发送选区，不追加聊天历史。 */
export async function translateSelection(providerId: string, text: string): Promise<string> {
  return invoke("agent_translate_selection", { providerId, text });
}

/** 同一快照重试复用请求身份，只有明确重新创建时才附加授权。 */
export async function prepareStudyNote(sessionId: string, providerId: string, selectedPaths: string[], requestId?: string, recreate?: boolean): Promise<StudyDraft> {
  const tzOffsetMinutes = -new Date().getTimezoneOffset();
  return invoke("agent_prepare_study_note", { sessionId, providerId, selectedPaths, tzOffsetMinutes, requestId: requestId ?? null, ...(recreate ? { recreate: true } : {}) });
}

/** 在 coordinateAgentWrite 内提交一次性草稿。 */
export async function saveStudyNote(id: string): Promise<AgentChange> {
  return invoke("agent_save_study_note", { id });
}

/** 放弃尚未提交的内存草稿，可重复调用。 */
export async function cancelStudyNote(id: string): Promise<void> {
  return invoke("agent_cancel_study_note", { id });
}
