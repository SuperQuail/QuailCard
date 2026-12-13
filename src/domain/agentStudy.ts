import type { AgentSession } from "./agent";

export interface StudyDraft {
  id: string;
  path: string;
  unchanged: boolean;
}

export interface StudyCall {
  stage: string;
  batch: number;
  attempt: number;
  system: string;
  input: string;
  output: string;
  inputTokens: number | null;
  outputTokens: number | null;
  cacheReadTokens: number | null;
  elapsedMs: number;
  error: string | null;
}

export const studyStages = {
  collecting: "收集资料", planning: "规划分批", generating: "生成中", merging: "合并中", retrying: "重试中",
};
export interface StudyProgress {
  requestId: string;
  sessionId: string;
  stage: keyof typeof studyStages;
  completed: number;
  total: number;
  estimatedInput: number;
  dialogues: number;
  reviews: number;
  words: number;
  model: string;
  call?: StudyCall | null;
}

export type StudyRecovery = "prepare" | "save" | "recreate" | "restart";

/** 只看会话里已保存的回答和正式复习，当前流式片段与未答问题均不算回答。 */
export function hasStudyContent(session: AgentSession | null): boolean {
  return !!session?.messages.some(message =>
    (message.kind === "text" && message.role === "assistant" && !!message.content.trim())
    || (message.kind === "review" && message.data?.practiceOnly !== true));
}
