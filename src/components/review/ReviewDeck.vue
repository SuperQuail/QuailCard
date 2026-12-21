<script setup lang="ts">
import { computed } from "vue";
import type { AiEvaluationResult, ReviewCard, ReviewRating, VocabReviewMode } from "../../domain/types";
import ReviewCardHost from "./ReviewCardHost.vue";

/**
 * 复习卡片叠：当前卡在上，下面按真实剩余张数露出最多 3 层卡片边。
 * 评分后的旧卡仍留在叠顶并沿评分方向滑走；它保持同一个 key 以保留揭晓/作答状态，但被 suspended 冻结键盘。
 */
const props = withDefaults(defineProps<{
  /** 当前要作答的卡片；完成时只渲染滑走中的旧卡，可为空。 */
  card: ReviewCard | null;
  index: number;
  total: number;
  busy: boolean;
  suspended?: boolean;
  aiGrading: boolean;
  vocabMode?: VocabReviewMode;
  leaving?: { card: ReviewCard; index: number; rating: ReviewRating } | null;
  evaluate: (id: string, answer: string, version: number) => Promise<AiEvaluationResult>;
  overrideRating?: (rating: ReviewRating) => Promise<void>;
}>(), { suspended: false, vocabMode: "dictation", leaving: null });

const emit = defineEmits<{
  rate: [rating: ReviewRating, answer?: string, answeredAt?: number];
  error: [message: string];
  next: [rating?: ReviewRating];
}>();

/** 叠里的一张卡：当前卡或正在滑走的旧卡。 */
interface DeckEntry {
  key: string;
  card: ReviewCard;
  index: number;
  leaving: boolean;
  rating?: ReviewRating;
}

/** 当前卡在前、滑走中的旧卡在后；旧卡 key 不变，Vue 复用同一实例以保留作答状态。 */
const entries = computed<DeckEntry[]>(() => {
  const list: DeckEntry[] = [];
  if (props.card) {
    list.push({ key: `${props.card.id}:${props.index}`, card: props.card, index: props.index, leaving: false });
  }
  if (props.leaving) {
    const item = props.leaving;
    list.push({ key: `${item.card.id}:${item.index}`, card: item.card, index: item.index, leaving: true, rating: item.rating });
  }
  return list;
});

/** 卡片叠的厚度：当前卡之后真正还未作答的张数，最多露 3 张边。 */
const underCount = computed<number>(() => (props.card ? Math.min(3, Math.max(0, props.total - props.index - 1)) : 0));

/** 只剩滑走中的旧卡时才给叠一个最小高度，避免绝对定位的旧卡高度塌成 0。 */
const leavingOnly = computed<boolean>(() => !props.card && Boolean(props.leaving));

/** 页眉题型：单词卡按当前模式显示「听写」或「认词」。 */
function kindLabel(card: ReviewCard): string {
  if (card.kind === "vocabulary") return props.vocabMode === "recognition" ? "认词" : "听写";
  if (card.kind === "cloze") return "填空";
  return "问答";
}

/** 页眉来源：优先卡片锚点文案，再退到来源摘录与文件名，保证页眉始终有内容。 */
function sourceLabel(card: ReviewCard): string {
  const anchor = card.sourceRef?.trim();
  if (anchor) return anchor;
  const excerpt = card.source?.excerpt?.trim();
  if (excerpt) return excerpt;
  return card.notePath.split(/[\\/]/).pop() ?? card.notePath;
}

/** 页眉序号：从 1 开始两位补零；旧卡滑走时仍显示它原来的序号。 */
function orderLabel(index: number): string {
  return String(index + 1).padStart(2, "0");
}

/** 把子卡片的用户评分原样交给外层会话用例。 */
function onRate(rating: ReviewRating, answer?: string, answeredAt?: number): void { emit("rate", rating, answer, answeredAt); }
/** 子卡片只上报安全错误消息。 */
function onError(message: string): void { emit("error", message); }
/** AI 判定确认后把最终档位带出，驱动旧卡选择滑出方向。 */
function onNext(rating?: ReviewRating): void { emit("next", rating); }
</script>

<template>
  <div class="deck relative w-full" :class="leavingOnly ? 'min-h-[400px]' : ''">
    <div
      v-for="n in underCount"
      :key="`under-${n}`"
      class="deck-under pointer-events-none absolute rounded-2xl border border-hairline bg-bg-paper"
      :style="{ '--i': String(n) }"
      aria-hidden="true"
    />

    <div
      v-for="entry in entries"
      :key="entry.key"
      class="deck-card relative z-10 flex flex-col rounded-2xl border border-hairline bg-bg-paper px-5 pt-4 pb-6 sm:px-7 sm:pt-5 sm:pb-7"
      :class="entry.leaving ? ['deck-card--leaving', `deck-card--leaving-${entry.rating}`] : ''"
    >
      <header class="flex items-center gap-2.5 text-[11.5px] text-ink-3">
        <span class="shrink-0 tracking-[0.14em]">{{ kindLabel(entry.card) }}</span>
        <span class="min-w-0 flex-1 truncate">{{ sourceLabel(entry.card) }}</span>
        <span class="shrink-0 font-mono text-[11px] tabular-nums">{{ orderLabel(entry.index) }}</span>
      </header>
      <div class="mt-4 flex flex-1 flex-col">
        <ReviewCardHost
          :card="entry.card"
          :busy="entry.leaving || props.busy"
          :suspended="entry.leaving || props.suspended"
          :ai-grading="props.aiGrading"
          :vocab-mode="props.vocabMode"
          :evaluate="props.evaluate"
          :override-rating="props.overrideRating"
          @rate="onRate"
          @error="onError"
          @next="onNext"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
/* 卡片叠：露边厚度与滑出方向沿用原型，但颜色全部取现有 Tailwind token。 */
.deck { padding-bottom: 30px; }

.deck-under {
  inset: 0 0 30px;
  transform: translateY(calc(10px * var(--i))) scaleX(calc(1 - 0.04 * var(--i)));
}

.deck-card { animation: deck-rise 0.22s ease-out; }

.deck-card--leaving {
  position: absolute;
  inset: 0 0 30px;
  z-index: 20;
  overflow: hidden;
  pointer-events: none;
  animation: deck-leave 0.3s cubic-bezier(0.4, 0, 0.9, 0.4) forwards;
}
.deck-card--leaving-again { --leave-x: -112%; --leave-y: 10%; --leave-r: -7deg; }
.deck-card--leaving-hard { --leave-x: 0%; --leave-y: 60%; --leave-r: 3deg; }
.deck-card--leaving-good { --leave-x: 0%; --leave-y: -60%; --leave-r: 0deg; }

@keyframes deck-leave {
  to { transform: translate(var(--leave-x), var(--leave-y)) rotate(var(--leave-r)); opacity: 0; }
}
@keyframes deck-rise {
  from { transform: translateY(10px) scaleX(0.96); }
}
@media (prefers-reduced-motion: reduce) {
  .deck-card, .deck-card--leaving { animation: none; }
}

/* 同一题型已在卡片叠页眉里标注，子卡内部的重复题型标签不再显示。 */
.deck-card :deep(.card-kind) { display: none; }
</style>
