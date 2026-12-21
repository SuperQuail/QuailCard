<script setup lang="ts">
import { ArrowLeft, BookOpen, CircleCheck, Layers, Pencil, Undo2 } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { isStructuredDeckPath } from "../domain/documentKind";
import type { CardKind, NoteSummary, ReviewCard, ReviewQueueFilter, ReviewRating, StudyDashboard, VocabReviewMode } from "../domain/types";
import { saveCard } from "../services/stores/cardStore";
import { aiGradingEnabled, getStudyDashboard, setVocabReviewMode, vocabReviewMode } from "../services/stores/reviewStore";
import { createReviewSession } from "../services/reviewSession";
import { resolveError } from "../utils/errorMessage";
import CardEditor from "./CardEditor.vue";
import ReviewContextDrawer from "./review/ReviewContextDrawer.vue";
import ReviewDeck from "./review/ReviewDeck.vue";
import ReviewLauncher from "./review/ReviewLauncher.vue";
import VirtualScrollbar from "./VirtualScrollbar.vue";
import { useBackLayer } from "../composables/useBackLayer";

/** 工作区滚动容器：浮层滚动条必须与它同级，因此根部多一层定位壳。 */
const reviewScroll = ref<HTMLElement | null>(null);

/**
 * 工作区复习：支持「学习看板 + 考场组卷」启动页与全屏做题模式；
 * 隐藏时保留队列与作答状态，支持侧滑看原文（O）、顺手改卡（E）与撤回上一张（Ctrl+Z）。
 */
const props = withDefaults(defineProps<{
  title: string;
  notePath: string | null;
  includeAll: boolean;
  /** 为 true 时展示学习看板与考场组卷界面，不自动加载题目。 */
  launcher?: boolean;
  /** 组卷筛选条件。 */
  filter?: ReviewQueueFilter | null;
  /** 纯练习模式（不改写正式复习排期）。 */
  practiceOnly?: boolean;
  /** 供组卷启动页聚合标签筛选。 */
  notes?: NoteSummary[];
  /** 供组卷启动页按目录筛选。 */
  folderNames?: string[];
  suspended?: boolean;
}>(), {
  launcher: false,
  filter: null,
  practiceOnly: false,
  notes: () => [],
  folderNames: () => [],
});

const emit = defineEmits<{
  close: [];
  "start-filtered": [payload: { title: string; filter: ReviewQueueFilter; practiceOnly: boolean }];
  "open-launcher": [];
}>();

const {
  loading, errorMessage, queue, index, stats, finished, busy, currentCard, canUndo,
  loadQueue, rate, evaluate, overrideLastRating, undoLast, replaceCard, nextCard, restartRound,
} = createReviewSession({
  paths: props.notePath ? [props.notePath] : [],
  includeAll: props.includeAll,
  id: crypto.randomUUID(),
  filter: props.filter,
  practiceOnly: props.practiceOnly,
});

const contextOpen = ref(false);
const editingOpen = ref(false);
const savingEdit = ref(false);
const dashboard = ref<StudyDashboard | null>(null);
const dashboardLoading = ref(false);
const dashboardError = ref("");

/** 加载学习看板汇总与近 12 周热力图。 */
async function loadDashboard(): Promise<void> {
  if (!props.launcher) return;
  dashboardLoading.value = true;
  dashboardError.value = "";
  try {
    dashboard.value = await getStudyDashboard();
  } catch (error) {
    dashboardError.value = resolveError(error);
  } finally {
    dashboardLoading.value = false;
  }
}

/** 当前卡之后还要作答的真实剩余张数，与卡片叠露出的厚度同一口径。 */
const remaining = computed(() => Math.max(0, queue.value.length - index.value - 1));
/** 单词组与独立卡组卡片由源 JSON 文件派生，禁止绕过源文件单改卡片副本。 */
const canEditCurrent = computed(() => Boolean(currentCard.value && !finished.value && !isStructuredDeckPath(currentCard.value.notePath)));
/** 本轮队列包含单词卡时，在顶栏显示「听写 / 认词」即时切换芯片。 */
const hasVocabulary = computed(() => queue.value.some((card) => card.kind === "vocabulary"));
/** 弹窗或抽屉打开时暂停单卡快捷键，避免误触发评分。 */
const cardSuspended = computed(() => Boolean(props.suspended || editingOpen.value || contextOpen.value));

/** 旧卡滑出动画时长（毫秒），与 ReviewDeck 的 CSS 动画保持一致。 */
const LEAVING_MS = 300;
/** 刚评分完、正在滑走的旧卡；保留 index 与评分方向供卡片叠渲染。 */
const leaving = ref<{ card: ReviewCard; index: number; rating: ReviewRating } | null>(null);
let leavingTimer: number | null = null;
let pendingRating: ReviewRating | null = null;

/** 系统要求减少动效时不等待滑出动画，直接切到下一张。 */
function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** 清理滑出计时器，避免卸载或撤回后残留旧卡覆盖当前卡。 */
function stopLeavingTimer(): void {
  if (leavingTimer !== null) {
    window.clearTimeout(leavingTimer);
    leavingTimer = null;
  }
}

/** 清空正在滑出的旧卡（撤回、重开、卸载时调用）。 */
function clearLeaving(): void {
  stopLeavingTimer();
  leaving.value = null;
}

/** 记下刚被评分的旧卡，让它在下一张出现时沿评分方向滑走；旧卡实例按 key 保留。 */
function beginLeaving(at: number): void {
  const card = queue.value[at];
  const rating = pendingRating;
  if (!card || !rating) {
    clearLeaving();
    return;
  }
  stopLeavingTimer();
  if (prefersReducedMotion()) {
    leaving.value = null;
    return;
  }
  leaving.value = { card, index: at, rating };
  leavingTimer = window.setTimeout(() => {
    leaving.value = null;
    leavingTimer = null;
  }, LEAVING_MS);
}

/** 队列推进 / 完成时启动旧卡滑出；撤回与重开则立即收掉旧卡，避免压在新卡上。 */
watch([index, finished], ([nextIndex, nextFinished], [prevIndex, prevFinished]) => {
  if (nextIndex > prevIndex) {
    beginLeaving(prevIndex);
  } else if (nextFinished && !prevFinished) {
    beginLeaving(nextIndex);
  } else {
    clearLeaving();
  }
});

/** 记录本次评分方向后交给会话用例；成功后由 index / finished 变化驱动旧卡滑出。 */
async function handleRate(rating: ReviewRating, answer?: string, answeredAt?: number): Promise<void> {
  pendingRating = rating;
  try {
    await rate(rating, answer, answeredAt);
  } finally {
    if (pendingRating === rating) pendingRating = null;
  }
}

/** AI 判定确认档位后的 next 事件：带出最终档位作为旧卡滑出方向。 */
async function handleNext(rating?: ReviewRating): Promise<void> {
  const chosen = rating ?? "good";
  pendingRating = chosen;
  try {
    await nextCard();
  } finally {
    if (pendingRating === chosen) pendingRating = null;
  }
}

/** 切换单词复习模式并持久化偏好；写盘失败只提示不阻断当前复习。 */
async function switchVocabMode(mode: VocabReviewMode): Promise<void> {
  if (vocabReviewMode.value === mode) return;
  try {
    await setVocabReviewMode(mode);
  } catch (error) {
    errorMessage.value = resolveError(error);
  }
}

/** 拆分编辑框中的采分点文本。 */
function splitRubric(text: string): string[] {
  return text.split(/[、,，\n]/).map((item) => item.trim()).filter(Boolean);
}

/** 现场保存卡片修改并热更新当前复习队列中的卡片。 */
async function handleEditSave(draft: { kind: CardKind; front: string; back: string; detail: string; example: string; rubric: string }): Promise<void> {
  const card = currentCard.value;
  if (!card || savingEdit.value) return;
  savingEdit.value = true;
  errorMessage.value = "";
  try {
    const updated = await saveCard({
      id: card.id,
      ...(card.revision === undefined ? {} : { expectedRevision: card.revision }),
      notePath: card.notePath,
      sourceRef: card.sourceRef,
      source: card.source ?? null,
      kind: draft.kind,
      front: draft.front,
      back: draft.back,
      detail: draft.detail,
      example: draft.example,
      aliases: card.aliases,
      rubric: splitRubric(draft.rubric),
    });
    replaceCard(updated);
    editingOpen.value = false;
  } catch (error) {
    errorMessage.value = resolveError(error);
  } finally {
    savingEdit.value = false;
  }
}

/** 会话级键盘：Esc 逐层关闭弹窗/抽屉/复习页（输入态先失焦，避免输入法取消误退出）；Ctrl+Z 撤回；O 切换原文；E 现场改卡。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || event.isComposing || event.keyCode === 229) return;
  const target = event.target as HTMLElement | null;
  if (event.key === "Escape") {
    if (editingOpen.value) {
      if (!savingEdit.value) editingOpen.value = false;
      return;
    }
    if (contextOpen.value) {
      contextOpen.value = false;
      return;
    }
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
      target.blur();
      return;
    }
    emit("close");
    return;
  }
  if (props.launcher) return;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "z") {
    if (canUndo.value && !editingOpen.value) {
      event.preventDefault();
      void undoLast();
    }
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey || editingOpen.value) {
    return;
  }
  const lower = event.key.toLowerCase();
  if (lower === "o" && currentCard.value && !finished.value) {
    event.preventDefault();
    contextOpen.value = !contextOpen.value;
    return;
  }
  if (lower === "e" && canEditCurrent.value) {
    event.preventDefault();
    editingOpen.value = true;
  }
}

/** Android 返回键：复用 Esc 的逐层关闭顺序（改卡弹窗 → 原文抽屉 → 失焦 → 关闭复习）。 */
useBackLayer(() => {
  if (props.suspended) return false;
  if (editingOpen.value) {
    if (!savingEdit.value) editingOpen.value = false;
    return true;
  }
  if (contextOpen.value) {
    contextOpen.value = false;
    return true;
  }
  const target = document.activeElement as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    target.blur();
    return true;
  }
  emit("close");
  return true;
});

onMounted(() => {
  if (props.launcher) {
    void loadDashboard();
  } else {
    void loadQueue();
  }
  window.addEventListener("keydown", handleKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  clearLeaving();
});
</script>

<template>
  <main class="relative flex min-h-0 min-w-0 flex-1" aria-label="复习工作区">
    <div class="flex min-h-0 min-w-0 flex-1 flex-col bg-bg-paper">
      <!-- 固定顶栏：返回、还剩 N 张与快捷工具；不再画进度条，卡片叠的厚度同时表达剩余 -->
      <header class="flex min-h-12 shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b border-hairline px-3 py-1.5">
        <button type="button" class="ghost-btn shrink-0 !px-2" aria-label="返回" @click="emit('close')">
          <ArrowLeft :size="14" /><span class="hidden sm:inline">返回</span>
        </button>
        <div v-if="launcher" class="flex min-w-0 flex-1 items-center justify-center gap-2">
          <p class="truncate text-[12px] font-medium">{{ title }}</p>
        </div>
        <div v-else class="flex min-w-0 flex-1 flex-col items-center justify-center leading-tight">
          <p class="text-[12.5px] text-ink-3" :title="title" aria-live="polite">
            <span class="sr-only">第 {{ Math.min(index + 1, queue.length) }} 张，共 {{ queue.length }} 张。</span>
            还剩 <b class="text-[16px] font-semibold tabular-nums text-ink">{{ remaining }}</b> 张
          </p>
          <p class="hidden max-w-full truncate text-[10px] text-ink-3 sm:block">
            {{ title }}<template v-if="practiceOnly"> · 仅练习 · 不改排期</template>
          </p>
        </div>
        <div v-if="!launcher" class="flex items-center gap-1">
          <!-- 单词复习模式切换：听写（写/核心词） vs 认词（阅读词速刷） -->
          <div
            v-if="hasVocabulary && !finished"
            class="mr-1 inline-flex rounded-md bg-bg-side p-0.5 text-[11px]"
            role="group"
            aria-label="单词复习模式"
          >
            <button
              type="button"
              class="rounded px-2 py-0.5 transition"
              :class="vocabReviewMode === 'dictation' ? 'bg-bg-paper font-medium text-ink shadow-xs' : 'text-ink-3 hover:text-ink-2'"
              @click="switchVocabMode('dictation')"
            >听写</button>
            <button
              type="button"
              class="rounded px-2 py-0.5 transition"
              :class="vocabReviewMode === 'recognition' ? 'bg-bg-paper font-medium text-ink shadow-xs' : 'text-ink-3 hover:text-ink-2'"
              @click="switchVocabMode('recognition')"
            >认词</button>
          </div>
          <button
            v-if="canUndo"
            type="button"
            class="icon-btn !size-7"
            title="撤回上一张（Ctrl+Z）"
            aria-label="撤回上一张"
            :disabled="busy"
            @click="undoLast"
          >
            <Undo2 :size="14" />
          </button>
          <button
            v-if="currentCard && !finished"
            type="button"
            class="icon-btn !size-7"
            :class="{ active: contextOpen }"
            title="查看原文上下文（O）"
            aria-label="查看原文上下文"
            @click="contextOpen = !contextOpen"
          >
            <BookOpen :size="14" />
          </button>
          <button
            v-if="canEditCurrent"
            type="button"
            class="icon-btn !size-7"
            title="编辑当前卡片（E）"
            aria-label="编辑当前卡片"
            @click="editingOpen = true"
          >
            <Pencil :size="14" />
          </button>
          <button
            type="button"
            class="icon-btn !size-7"
            title="回到复习看板与组卷"
            aria-label="回到复习看板与组卷"
            @click="emit('open-launcher')"
          >
            <Layers :size="14" />
          </button>
        </div>
      </header>
      <!-- 滚动内容区：用 my-auto 安全居中，长卡片从顶部开始滚动不截断题干 -->
      <div class="relative flex min-h-0 min-w-0 flex-1">
        <div ref="reviewScroll" class="soft-scrollbar flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto" :class="launcher ? '' : 'px-4 sm:px-6'">
          <!-- 学习看板与考场组卷启动页 -->
          <ReviewLauncher
            v-if="launcher"
            :notes="notes"
            :folder-names="folderNames"
            :dashboard="dashboard"
            :dashboard-loading="dashboardLoading"
            :dashboard-error="dashboardError"
            @start="emit('start-filtered', $event)"
            @close="emit('close')"
          />

          <!-- 加载与空队列 -->
          <section v-else-if="loading || queue.length === 0" class="my-auto flex flex-col items-center py-8 text-center">
            <p class="text-[14px] font-medium">{{ loading ? "正在加载复习队列" : errorMessage || "当前筛选条件下没有需要复习的卡片" }}</p>
            <div class="mt-4 flex gap-2">
              <button v-if="filter" type="button" class="primary-btn" @click="emit('open-launcher')">调整筛选条件</button>
              <button type="button" class="ghost-btn" @click="emit('close')">返回笔记</button>
            </div>
          </section>

          <!-- 完成页 -->
          <section v-else-if="finished && !leaving" class="my-auto flex flex-col items-center py-8 text-center">
            <CircleCheck :size="34" class="text-success" />
            <h2 class="mt-4 text-[18px] font-semibold">本轮复习完成</h2>
            <p class="mt-1 text-[12px] text-ink-3">共复习 {{ queue.length }} 张卡片{{ practiceOnly ? "（纯练习模式，未修改排期）" : "" }}</p>
            <div class="mt-6 grid grid-cols-3 gap-3 text-center">
              <div class="rounded-lg bg-bg-side px-5 py-3">
                <p class="text-[18px] font-semibold tabular-nums text-success">{{ stats.good }}</p>
                <p class="mt-0.5 text-[10px] text-ink-3">记得</p>
              </div>
              <div class="rounded-lg bg-bg-side px-5 py-3">
                <p class="text-[18px] font-semibold tabular-nums text-warning">{{ stats.hard }}</p>
                <p class="mt-0.5 text-[10px] text-ink-3">困难</p>
              </div>
              <div class="rounded-lg bg-bg-side px-5 py-3">
                <p class="text-[18px] font-semibold tabular-nums text-danger">{{ stats.again }}</p>
                <p class="mt-0.5 text-[10px] text-ink-3">忘记</p>
              </div>
            </div>
            <div class="mt-8 flex flex-wrap justify-center gap-2">
              <button v-if="canUndo" type="button" class="ghost-btn" :disabled="busy" @click="undoLast">
                <Undo2 :size="14" />撤回上一张
              </button>
              <button v-if="filter" type="button" class="ghost-btn" @click="emit('open-launcher')">返回复习中心</button>
              <button type="button" class="ghost-btn" @click="emit('close')">返回笔记</button>
              <button type="button" class="primary-btn" @click="restartRound">再来一轮</button>
            </div>
          </section>

          <!-- 卡片叠：当前卡 + 最多 3 层真实剩余露边；评分后旧卡滑出，完成页等它离开再出现 -->
          <section v-else-if="currentCard" class="mx-auto my-auto w-full max-w-[660px] py-6 sm:py-8">
            <ReviewDeck
              :card="finished ? null : currentCard"
              :index="index"
              :total="queue.length"
              :busy="busy"
              :suspended="cardSuspended"
              :ai-grading="aiGradingEnabled"
              :vocab-mode="vocabReviewMode"
              :leaving="leaving"
              :evaluate="evaluate"
              :override-rating="overrideLastRating"
              @rate="handleRate"
              @error="errorMessage = $event"
              @next="handleNext"
            />

            <p v-if="errorMessage && !loading" class="mt-4 text-center text-[11px] text-danger">{{ errorMessage }}</p>
          </section>
        </div>
        <VirtualScrollbar :target="reviewScroll" />
      </div>
    </div>

    <!-- 侧滑原文抽屉 -->
    <ReviewContextDrawer
      v-if="!launcher && currentCard && !finished"
      :open="contextOpen"
      :note-path="currentCard.notePath"
      :source="currentCard.source"
      :source-ref="currentCard.sourceRef"
      :card-id="currentCard.id"
      @close="contextOpen = false"
    />

    <!-- 复习现场改卡弹窗 -->
    <CardEditor
      v-if="!launcher && editingOpen && currentCard"
      :kind="currentCard.kind"
      :editing-id="currentCard.id"
      :front="currentCard.front"
      :back="currentCard.back"
      :detail="currentCard.detail"
      :example="currentCard.example"
      :rubric="currentCard.rubricPoints.join('、')"
      :busy="savingEdit"
      @close="editingOpen = false"
      @save="handleEditSave"
    />
  </main>
</template>
