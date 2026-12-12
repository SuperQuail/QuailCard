import { invoke } from "@tauri-apps/api/core";
import type { AgentSession } from "../domain/agent";

/** 仅更新后端请求上下文，返回保留完整展示历史的会话。 */
export async function compactContext(sessionId: string, providerId: string): Promise<AgentSession> {
  return invoke<AgentSession>("agent_compact_context", { sessionId, providerId });
}
