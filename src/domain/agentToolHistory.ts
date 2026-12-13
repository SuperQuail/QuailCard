import type { AgentMessage, AgentToolDetail, AgentToolRow } from "./agent";
import { toolSummary } from "./agentToolSummary";

interface Entry { message: AgentMessage; following?: AgentMessage[] }

/** 只合并相邻的公开工具消息。保留原消息和身份，正文、交互块和旧协议都是分界。 */
export function toolTimeline(messages: readonly AgentMessage[]): Entry[] {
  const entries: Entry[] = [];
  let batch: Entry | undefined;
  for (const message of messages) {
    const rows = message.kind === "tool_calls" ? message.data?.rows : null;
    if (!Array.isArray(rows) || !rows.length) {
      batch = undefined;
      entries.push({ message });
    } else if (batch && batch.message.role === message.role) {
      (batch.following ??= []).push(message);
    } else {
      batch = { message };
      entries.push(batch);
    }
  }
  return entries;
}

/** 旧记录只能显示有界公开字段，绝不从调用协议或结果正文重建。 */
function details(value: unknown): AgentToolDetail[] {
  if (!Array.isArray(value)) return [];
  return value.slice(0, 20).flatMap((item: unknown) => {
    if (!item || typeof item !== "object") return [];
    const field = item as Record<string, unknown>;
    if (typeof field.label !== "string" || typeof field.value !== "string") return [];
    return [{ label: field.label.slice(0, 60), value: field.value.slice(0, 300) }];
  });
}

/** 只接受公开行。取消沿用宿主已有的错误码，不能凭文案推断执行状态。 */
function projectRow(item: unknown, messageId: string, rootId?: string) {
  if (!item || typeof item !== "object") return;
  const source = item as Record<string, unknown>;
  const { id, name, summary, state } = source;
  if (typeof id !== "string" || typeof name !== "string" || typeof summary !== "string"
    || (state !== "running" && state !== "ok" && state !== "error")) return;
  const errorCode = typeof source.errorCode === "string" && /^[A-Z][A-Z0-9_]{0,79}$/.test(source.errorCode) ? source.errorCode : "";
  const targetId = typeof source.traceSessionId === "string" && source.traceSessionId.trim() ? source.traceSessionId : "";
  const fields = details(source.details);
  const row: AgentToolRow = { id, name, summary, state, details: fields, errorCode };
  const cancelled = state === "error" && (errorCode === "AGENT_CANCELLED" || errorCode === "VIDEO_CANCELLED");
  return {
    key: JSON.stringify([rootId, messageId, targetId, id]), id, name, targetId, errorCode, fields,
    state: cancelled ? "cancelled" : state, ...toolSummary(row),
    durationMs: source.durationMs, delivery: source.delivery,
  } as const;
}

export type ToolHistoryRow = NonNullable<ReturnType<typeof projectRow>>;

/** 每组只包含同一目标会话内连续成功的同名调用，失败、运行、取消和不可识别的行单独展示。 */
export function toolGroups(message: AgentMessage, following: readonly AgentMessage[] = [], rootId?: string) {
  const groups: ToolHistoryRow[][] = [];
  let batch: ToolHistoryRow[] | undefined;
  for (const entry of [message, ...following]) {
    const rows = entry.kind === "tool_calls" ? entry.data?.rows : null;
    if (!Array.isArray(rows)) { batch = undefined; continue; }
    for (const item of rows) {
      const row = projectRow(item, entry.id, rootId);
      if (!row) { batch = undefined; continue; }
      const merge = row.state === "ok" && row.name && row.name !== "unknown_tool" && row.id;
      if (merge && batch && batch[0].name === row.name && batch[0].targetId === row.targetId) {
        batch.push(row);
      } else {
        const group = [row];
        groups.push(group);
        batch = merge ? group : undefined;
      }
    }
  }
  return groups;
}
