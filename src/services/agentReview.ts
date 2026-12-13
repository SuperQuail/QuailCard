import type { ReviewQueueFilter } from "../domain/types";
import * as api from "../api/agent";
import type { AgentMessage } from "../domain/agent";
import { createReviewSession, type ReviewSessionFlow, type ReviewSnapshot } from "./reviewSession";

const flows = new Map<string, ReviewSessionFlow>();
/** 每个消息块保持独立复习状态，切换笔记不会重置作答进度。 */
export function agentReviewFlow(sessionId: string, message: AgentMessage, scope: string[] | null = []): ReviewSessionFlow {
  const data = message.data ?? {};
  const original = Array.isArray(data.paths) ? data.paths as string[] : [];
  const paths = scope?.length ? (original.length ? original.filter(path => scope.includes(path)) : scope) : original;
  const mode = (data.mode ?? (data.includeAll ? "notes" : "today")) as ReviewQueueFilter["mode"];
  const blocked = !scope || !Array.isArray(data.paths) || (!!scope.length && !paths.length)
    || (mode === "notes" && !original.length)
    || (mode === "cards" && (!Array.isArray(data.cardIds) || !data.cardIds.length))
    || (data.practiceOnly !== undefined && typeof data.practiceOnly !== "boolean");
  const filter: ReviewQueueFilter = { mode, paths, cardIds: (data.cardIds ?? []) as string[],
    limit: (data.limit ?? undefined) as number | undefined, order: (data.order ?? undefined) as ReviewQueueFilter["order"] };
  const practiceOnly = data.practiceOnly === true;
  const key = JSON.stringify([sessionId, message.id, filter, practiceOnly, blocked]);
  let flow = flows.get(key);
  if (!flow) {
    flow = createReviewSession({ id: message.id, paths, includeAll: mode === "notes", filter, blocked, practiceOnly,
      saved: data.progress as ReviewSnapshot | undefined,
      // 练习不进入正式复习进度账本，当前窗口内仍可切换消息续练。
      persist: practiceOnly ? undefined : progress => api.saveReview(sessionId, message.id, progress as unknown as Record<string, unknown>),
    });
    flows.set(key, flow);
  }
  return flow;
}
/** 换库前释放会话缓存，防止前一知识库内容留在下一工作区。 */
export function clearAgentReviews(): void { flows.clear(); }
/** 评分请求完成前不能换库或启动会话写入，避免迟到结果修改另一知识库。 */
export function agentReviewsBusy(): boolean { return [...flows.values()].some(flow => flow.busy.value || flow.loading.value); }
/** 界面退出先卸载交互，再等待已经提交的评分落盘。 */
export async function settleAgentReviews(): Promise<void> { while (agentReviewsBusy()) await new Promise(resolve => setTimeout(resolve, 100)); }
