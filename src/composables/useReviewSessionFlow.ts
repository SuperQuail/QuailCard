import { ref, watch } from "vue";
import type { ReviewQueueFilter } from "../domain/types";
import { vaultPath } from "../services/stores/vaultStore";
import { activeNoteCards } from "../services/stores/cardStore";
import { activeNotePath, findNote } from "../services/stores/noteStore";

/** 复习会话状态。 */
export interface ReviewSession {
  id?: string;
  open: boolean;
  title: string;
  notePath: string | null;
  includeAll: boolean;
  /** 为 true 时展示学习看板与考场组卷启动页。 */
  launcher?: boolean;
  /** 自定义组卷筛选条件。 */
  filter?: ReviewQueueFilter | null;
  /** 仅练习，不改写正式排期。 */
  practiceOnly?: boolean;
}

/** 复习会话用例：支持单篇文档直达、学习看板组卷与考前突击/错题特训。 */
export function useReviewSessionFlow(options: { showToast: (message: string) => void }) {
  const reviewSession = ref<ReviewSession>({ open: false, title: "", notePath: null, includeAll: false, launcher: false, filter: null, practiceOnly: false });

  /** 换库后丢弃旧队列，避免在另一知识库继续评分。 */
  watch(vaultPath, () => {
    reviewSession.value = { open: false, title: "", notePath: null, includeAll: false, launcher: false, filter: null, practiceOnly: false };
  });

  /** 开始复习当前文档（笔记、单词组或独立卡组；无卡片时提示）。 */
  function startReviewFromNote(): void {
    if (reviewSession.value.id && !reviewSession.value.launcher && reviewSession.value.notePath === activeNotePath.value && reviewSession.value.includeAll) {
      reviewSession.value.open = true;
      return;
    }
    if (activeNoteCards.value.length === 0) {
      options.showToast("当前文档还没有卡片，先创建几张吧");
      return;
    }
    const title = findNote(activeNotePath.value)?.title ?? "";
    reviewSession.value = {
      id: crypto.randomUUID(),
      open: true,
      title: `复习 · ${title}`,
      notePath: activeNotePath.value,
      includeAll: true,
      launcher: false,
      filter: null,
      practiceOnly: false,
    };
  }

  /** 工作区入口优先恢复正在进行的会话，首次进入展示学习看板与组卷启动页。 */
  function startTodayReview(): void {
    if (reviewSession.value.id) {
      reviewSession.value.open = true;
      return;
    }
    reviewSession.value = {
      id: crypto.randomUUID(),
      open: true,
      title: "复习中心",
      notePath: null,
      includeAll: false,
      launcher: true,
      filter: null,
      practiceOnly: false,
    };
  }

  /** 从组卷启动页按筛选条件启动新一轮复习。 */
  function startFilteredReview(payload: { title: string; filter: ReviewQueueFilter; practiceOnly: boolean }): void {
    reviewSession.value = {
      id: crypto.randomUUID(),
      open: true,
      title: payload.title,
      notePath: null,
      includeAll: false,
      launcher: false,
      filter: payload.filter,
      practiceOnly: payload.practiceOnly,
    };
  }

  /** 回到学习看板与考场组卷页（刷新最新统计）。 */
  function openReviewLauncher(): void {
    reviewSession.value = {
      id: crypto.randomUUID(),
      open: true,
      title: "复习中心",
      notePath: null,
      includeAll: false,
      launcher: true,
      filter: null,
      practiceOnly: false,
    };
  }

  return { reviewSession, startReviewFromNote, startTodayReview, startFilteredReview, openReviewLauncher };
}
