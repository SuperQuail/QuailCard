import { computed, onScopeDispose, ref, watch } from "vue";
import { listHiddenCards, maintainCard } from "../api/backend";
import type { NoteCard } from "../domain/types";
import { activeNotePath } from "../services/stores/noteStore";
import { reloadActiveCards } from "../services/stores/cardStore";
import { refreshStats } from "../services/stores/reviewStore";
import { resolveError } from "../utils/errorMessage";
import type { ConfirmRequest } from "./useConfirm";

type View = "current" | "archived" | "trashed";
type Action = "active" | "suspended" | "archived" | "trash" | "restore" | "permanent";
const messages = {
  active: "已启用", suspended: "已暂停", archived: "已归档", trash: "已移至回收站",
  restore: "已恢复", permanent: "已永久删除", undo: "已撤销",
};

/** 隐藏卡片仅供当前侧栏预览，不能混入正文标记或复习列表。 */
export function useCardMaintenance(props: { confirm?: (request: ConfirmRequest) => Promise<boolean> }) {
  const view = ref<View>("current");
  const hidden = ref<NoteCard[]>([]);
  const loading = ref(false);
  const saving = ref(false);
  const busy = computed(() => loading.value || saving.value);
  const error = ref("");
  const message = ref("");
  const undoId = ref<string | null>(null);
  let hiddenRevision: number | undefined;
  let generation = 0;
  let request = 0;

  /** 切换笔记后，旧确认框、撤销令牌和未完成请求全部失效。 */
  function reset(): void {
    generation++;
    request++;
    view.value = "current";
    hidden.value = [];
    loading.value = saving.value = false;
    error.value = message.value = "";
    undoId.value = null;
  }
  watch(activeNotePath, reset, { flush: "sync" });
  onScopeDispose(reset);

  /** 只发布同一版本的完整分页结果，避免切换视图后旧响应覆盖新列表。 */
  async function loadHidden(): Promise<void> {
    const token = ++request;
    const path = activeNotePath.value;
    const status = view.value;
    hidden.value = [];
    loading.value = false;
    if (!path || status === "current") return;
    loading.value = true;
    try {
      const cards: NoteCard[] = [];
      let offset = 0;
      let revision: number | undefined;
      while (true) {
        const page = await listHiddenCards(path, status, offset);
        if (token !== request) return;
        if (revision !== undefined && revision !== page.revision) throw new Error("卡片已变更，请刷新");
        revision = page.revision;
        cards.push(...page.items);
        if (!page.hasMore) break;
        if (page.nextOffset == null || page.nextOffset <= offset) throw new Error("卡片分页异常，请刷新");
        offset = page.nextOffset;
      }
      hiddenRevision = revision;
      hidden.value = cards;
    } catch (cause) {
      if (token === request) error.value = resolveError(cause);
    } finally {
      if (token === request) loading.value = false;
    }
  }

  /** 每次打开归档或回收站都重新查询，普通列表沿用笔记域数据。 */
  function select(next: View): void {
    if (saving.value) return;
    view.value = next;
    error.value = "";
    void loadHidden();
  }

  /** 已提交的操作保留撤销入口，刷新失败只提示重新读取。 */
  async function refresh(): Promise<void> {
    const token = generation;
    error.value = "";
    const results = await Promise.allSettled([reloadActiveCards(), refreshStats(), loadHidden()]);
    if (token === generation && results.some((result) => result.status === "rejected")) {
      error.value = "卡片或统计刷新失败";
    }
  }

  /** 删除需明确确认，回收站只允许专用恢复和永久删除，所有操作均保留笔记原文。 */
  async function apply(action: Action | "undo", card?: NoteCard): Promise<void> {
    const path = activeNotePath.value;
    if (busy.value || !path || (card && card.notePath !== path)) return;
    const token = generation;
    saving.value = true;
    try {
      let input: Parameters<typeof maintainCard>[0];
      if (action === "undo") {
        if (!undoId.value) return;
        input = { name: "undo_card_edit", args: { path, undoId: undoId.value } };
      } else {
        if (!card || (card.status === "trashed") !== (action === "restore" || action === "permanent")) return;
        // 当前列表使用用户看到的题面版本，归档和回收站使用整篇分页时取得的版本。
        const expectedRevision = view.value === "current" ? card.revision : hiddenRevision;
        const target = { path, cardIds: [card.id], expectedRevision };
        if (action === "trash" || action === "permanent") {
          const permanent = action === "permanent";
          const confirmed = await props.confirm?.({
            title: permanent ? "永久删除这张卡片？" : "将卡片移至回收站？",
            body: permanent ? "卡片及复习记录将永久删除，无法撤销。" : "可在这篇笔记的回收站中恢复卡片和复习记录。",
            confirmLabel: permanent ? "永久删除" : "移至回收站", danger: true,
          });
          if (!confirmed || token !== generation) return;
          input = { name: "delete_card", args: { ...target, mode: action, confirmDelete: true } };
        } else if (action === "restore") {
          input = { name: "delete_card", args: { ...target, mode: action } };
        } else {
          input = { name: "set_card_status", args: { ...target, status: action } };
        }
      }
      const result = await maintainCard(input);
      if (token !== generation) {
        void refreshStats().catch(() => {});
        if (activeNotePath.value === path) void reloadActiveCards().catch(() => {});
        return;
      }
      undoId.value = action === "permanent" || action === "undo" ? null : result.undoId ?? null;
      message.value = messages[action];
      await refresh();
    } catch (cause) {
      if (token === generation) error.value = resolveError(cause);
    } finally {
      if (token === generation) saving.value = false;
    }
  }

  return { view, hidden, busy, loading, saving, error, message, undoId, select, apply, refresh };
}
