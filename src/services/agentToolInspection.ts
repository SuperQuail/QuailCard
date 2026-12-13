import { ref, shallowRef, watch } from "vue";
import { toolInspection } from "../api/agent";
import type { AgentToolDelivery, AgentToolInspection } from "../domain/agent";

export const deliveryLabels: Record<AgentToolDelivery, string> = {
  pending: "尚未发送", sent: "已发送", compressed: "压缩后发送", omitted: "已从上下文移除",
  unknown: "缺少发送历史依据", notSent: "未发送",
};
/** 不允许任意字符串或原型属性作为状态标签。 */
export function deliveryOf(value: unknown): AgentToolDelivery {
  return typeof value === "string" && Object.prototype.hasOwnProperty.call(deliveryLabels, value)
    ? value as AgentToolDelivery : "unknown";
}
/** 缺失计数不等于零。 */
export function countOf(value: unknown) {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : undefined;
}
/** 详情命令已筛掉协议数据。保留压缩摘录、重复提示和生成工具的平铺业务字段。 */
function business(value: unknown) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return undefined;
  const record = value as Record<string, unknown>;
  if (typeof record.ok !== "boolean") return undefined;
  const privateFields = new Set(["protocol", "assistant", "replay", "reasoning", "responseItems", "headers", "tool_call_id"]);
  return Object.fromEntries(Object.entries(record).filter(([key]) => !privateFields.has(key)));
}
/** 仅取详情命令中的公开字段，实际发送内容不能由结果推算。 */
function project(data: AgentToolInspection) {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("INVALID_INSPECTION");
  const delivery = deliveryOf(data.delivery);
  return {
    arguments: data.arguments, previousArguments: data.previousArguments, result: business(data.result), delivery,
    sent: delivery === "sent" || delivery === "compressed"
      ? (data.sent && typeof data.sent === "object" && "ok" in data.sent ? business(data.sent) : data.sent) : undefined,
    partialArguments: data.partialArguments === true, truncated: data.truncated === true,
    durationMs: countOf(data.durationMs), resultChars: countOf(data.resultChars), sentChars: countOf(data.sentChars),
    imageCount: countOf(data.imageCount), sentImageCount: countOf(data.sentImageCount),
    thumbnails: Array.isArray(data.thumbnails) ? data.thumbnails.slice(0, 12).filter(url =>
      typeof url === "string" && url.length <= 512 * 1024 && /^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/.test(url)) : [],
  };
}

interface Request {
  sessionId: string; targetId: string; rowId: string; state: string; delivery?: AgentToolDelivery;
}
/** 每个展开行独立持有浅快照。刷新、折叠或切换时使之前的请求失效。 */
export function useAgentToolInspection(request: Request) {
  const detail = shallowRef<ReturnType<typeof project>>();
  const failed = ref(false);
  const revision = ref(0);
  watch([() => request.sessionId, () => request.targetId, () => request.rowId,
    () => request.state, () => request.delivery, revision], async (_, __, onCleanup) => {
    let current = true;
    onCleanup(() => { current = false; });
    detail.value = undefined;
    failed.value = false;
    try {
      const data = await toolInspection(request.sessionId, request.targetId, request.rowId);
      if (current) detail.value = project(data);
    } catch {
      if (current) failed.value = true;
    }
  }, { immediate: true });
  return { detail, failed, retry: () => revision.value++ };
}
