<script setup lang="ts">
import { computed, type Component } from "vue";
import type { AiEvaluationResult, CardKind, ReviewCard, ReviewRating, VocabReviewMode } from "../../domain/types";
import AiJudgeCard from "./AiJudgeCard.vue";
import ClozeReviewCard from "./ClozeReviewCard.vue";
import DictationCard from "./DictationCard.vue";
import SelfReviewCard from "./SelfReviewCard.vue";
import VocabFlashCard from "./VocabFlashCard.vue";

const props = withDefaults(defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
  aiGrading: boolean;
  vocabMode?: VocabReviewMode;
  evaluate: (id: string, answer: string, version: number) => Promise<AiEvaluationResult>;
  overrideRating?: (rating: ReviewRating) => Promise<void>;
}>(), {
  vocabMode: "dictation",
});

const emit = defineEmits<{ rate: [rating: ReviewRating, answer?: string, answeredAt?: number]; error: [message: string]; next: [rating?: ReviewRating] }>();
/** 仅把组件需要的属性和事件交给对应学习方式。 */
function commonProps() { return { card: props.card, busy: props.busy, suspended: props.suspended }; }
/** 评分事件属于用户动作，由外层共享用例执行。 */
function rate(rating: ReviewRating, answer?: string, answeredAt?: number): void {
  emit("rate", rating, answer, answeredAt);
}
/** 子卡片只上报安全错误消息。 */
function error(message: string): void { emit("error", message); }
/** 下一题只推进已经提交的当前卡片；AI 判定确认的最终档位一并带出，供旧卡选择滑出方向。 */
function next(rating?: ReviewRating): void { emit("next", rating); }

interface StrategyEntry {
  component: Component;
  bindings: () => Record<string, unknown>;
  events: Record<string, (...args: never[]) => void>;
  modeKey: string;
}

const manual: StrategyEntry = { component: SelfReviewCard, bindings: commonProps, events: { rate }, modeKey: "manual" };
const cloze: StrategyEntry = { component: ClozeReviewCard, bindings: commonProps, events: { rate }, modeKey: "cloze" };
const dictation: StrategyEntry = { component: DictationCard, bindings: commonProps, events: { rate, error }, modeKey: "dictation" };
const recognition: StrategyEntry = { component: VocabFlashCard, bindings: commonProps, events: { rate }, modeKey: "recognition" };
const ai: StrategyEntry = {
  component: AiJudgeCard,
  bindings: () => ({ ...commonProps(), evaluate: props.evaluate, overrideRating: props.overrideRating }),
  events: { error, next },
  modeKey: "ai",
};

/** 策略表：按卡片类型注册对应展示策略，新增卡型或模式不扩写模板条件链。 */
const vocabStrategies: Record<VocabReviewMode, StrategyEntry> = { dictation, recognition };
const qaStrategies = { manual, ai };
const kindStrategies: Record<CardKind, () => StrategyEntry> = {
  vocabulary: () => vocabStrategies[props.vocabMode],
  cloze: () => cloze,
  qa: () => qaStrategies[props.aiGrading ? "ai" : "manual"],
  ai: () => qaStrategies[props.aiGrading ? "ai" : "manual"],
};

const entry = computed<StrategyEntry>(() => (kindStrategies[props.card.kind] ?? kindStrategies.qa)());
/** 模式切换时同步重建单卡状态，避免跨模式残留未提交作答。 */
const cardKey = computed(() => `${props.card.id}:${props.card.version}:${props.card.revision}:${entry.value.modeKey}`);
</script>
<template>
  <component :is="entry.component" :key="cardKey" v-bind="entry.bindings()" v-on="entry.events" />
</template>
