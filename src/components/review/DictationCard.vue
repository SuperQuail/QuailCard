<script setup lang="ts">
import { Check, Lightbulb, Volume2, X } from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { buildWordHint, maskWordInExample } from "../../domain/dictationHint";
import { checkDictation, synthesizeSpeech } from "../../services/stores/reviewStore";
import { resolveError } from "../../utils/errorMessage";
import type { ReviewCard } from "../../domain/types";
import RatingRow from "./RatingRow.vue";

/**
 * 单词听写卡：后端权威判定拼写，支持例句挖空防同义词撞车、Tab 渐进提示与朗读。
 * 本地状态（作答、判定结果、提示级别、揭示）随卡片 :key 重建自动重置。
 */
const props = defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  rate: [rating: "again" | "hard" | "good", answer?: string, answeredAt?: number];
  error: [message: string];
}>();

const answer = ref("");
const checkedAnswer = ref<string>();
let answeredAt: number | undefined;
/** 只保存实际检查过的听写，不把放弃时的草稿当作回答。 */
function rate(rating: "again" | "hard" | "good"): void {
  emit("rate", rating, checkedAnswer.value, answeredAt);
}
const answerInput = ref<HTMLInputElement | null>(null);
const correct = ref<boolean | null>(null);
const expected = ref("");
const revealed = ref(false);
const speaking = ref(false);
const hintLevel = ref(0);

const exampleSegments = computed(() => maskWordInExample(props.card.example, props.card.back, props.card.aliases));
/** 只有例句真正命中并挖空目标词时，才在揭示前展示挖空例句，防止不规则变形意外泄题。 */
const hasMaskedExample = computed(() => exampleSegments.value.some((seg) => seg.masked));
const hintText = computed(() => buildWordHint(props.card.back, hintLevel.value));

/** 展开下一级字母提示。 */
function showNextHint(): void {
  if (revealed.value) return;
  hintLevel.value += 1;
}

/** 提交听写答案（后端权威判定）。 */
async function check(): Promise<void> {
  if (!answer.value.trim() || props.busy) {
    return;
  }
  try {
    const submitted = answer.value;
    const submittedAt = performance.now();
    const result = await checkDictation(props.card.id, submitted);
    if (revealed.value || answer.value !== submitted) return;
    answeredAt = submittedAt;
    checkedAnswer.value = submitted;
    correct.value = result.correct;
    expected.value = result.expected;
    revealed.value = true;
  } catch (error) {
    emit("error", resolveError(error));
  }
}

/** 放弃作答直接显示答案。 */
function reveal(): void {
  if (correct.value === null) {
    correct.value = false;
    expected.value = props.card.back;
  }
  revealed.value = true;
}

/** 朗读单词发音：优先后端合成，失败回退浏览器 TTS。 */
async function speak(): Promise<void> {
  if (speaking.value) {
    return;
  }
  speaking.value = true;
  try {
    const dataUrl = await synthesizeSpeech(props.card.back);
    if (dataUrl) {
      await new Audio(dataUrl).play();
      speaking.value = false;
      return;
    }
  } catch {
    // 后端合成失败时回退浏览器内置语音。
  }
  const utterance = new SpeechSynthesisUtterance(props.card.back);
  utterance.lang = "en-US";
  utterance.onend = () => {
    speaking.value = false;
  };
  utterance.onerror = () => {
    speaking.value = false;
  };
  window.speechSynthesis.speak(utterance);
}

/** 输入框回车检查答案：忽略输入法组合期，避免中文输入法回车误提交。 */
function handleInputEnter(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return;
  void check();
}

/** 听写卡键盘：未揭示时 Tab 展开提示（不劫持外部输入框），空格提交/揭示，揭示后 1/2/3 自评。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || props.busy) return;
  const target = event.target as HTMLElement | null;
  const inOtherInput = (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)
    && target !== answerInput.value;
  if (event.key === "Tab" && !revealed.value && !inOtherInput) {
    event.preventDefault();
    showNextHint();
    return;
  }
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (event.key === " ") {
    event.preventDefault();
    if (!revealed.value) {
      if (answer.value.trim()) {
        void check();
      } else {
        reveal();
      }
    }
    return;
  }
  if (["1", "2", "3"].includes(event.key) && revealed.value) {
    rate(event.key === "1" ? "again" : event.key === "2" ? "hard" : "good");
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
  if (!props.suspended) {
    void nextTick(() => answerInput.value?.focus());
  }
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  window.speechSynthesis?.cancel();
});
</script>

<template>
  <div class="text-center">
    <p class="card-kind text-[11px] tracking-wide text-ink-3 uppercase">听写</p>
    <h2 class="note-title mt-4">{{ card.front }}</h2>
    <p v-if="card.detail" class="mt-2 font-mono text-[13px] text-ink-3">{{ card.detail }}</p>

    <!-- 揭示前展示自动挖空例句，靠语境避免同义词撞车 -->
    <p
      v-if="!revealed && hasMaskedExample"
      class="mx-auto mt-3 max-w-[520px] rounded-lg bg-bg-side/70 px-4 py-2.5 font-serif text-[14px] leading-6 text-ink-2 italic"
    >
      <template v-for="(seg, idx) in exampleSegments" :key="idx">
        <span
          v-if="seg.masked"
          class="mx-1 inline-block min-w-14 border-b-2 border-accent/70 align-baseline not-italic"
          aria-label="待填写单词"
        >&nbsp;</span>
        <template v-else>{{ seg.text }}</template>
      </template>
    </p>

    <div class="mt-3 flex items-center justify-center gap-2">
      <button type="button" class="ghost-btn" :disabled="speaking" @click="speak">
        <Volume2 :size="14" />{{ speaking ? "朗读中…" : "听发音" }}
      </button>
      <button v-if="!revealed" type="button" class="ghost-btn" @click="showNextHint">
        <Lightbulb :size="14" />提示 <kbd class="kbd ml-0.5">Tab</kbd>
      </button>
    </div>

    <p v-if="!revealed && hintText" class="mt-2.5 font-mono text-[14px] tracking-wider text-accent-strong">
      {{ hintText }}
    </p>
  </div>

  <div class="mt-7">
    <div class="flex items-center gap-2 rounded-lg border bg-bg-paper p-1.5 transition" :class="correct === true ? 'border-success' : correct === false ? 'border-danger' : 'border-hairline focus-within:border-accent'">
      <input ref="answerInput" v-model="answer" class="h-10 min-w-0 flex-1 bg-transparent px-2.5 text-center text-[16px] tracking-wide !outline-none focus:!outline-none focus-visible:!outline-none" :disabled="revealed" placeholder="输入单词" @keydown.enter="handleInputEnter" />
      <span v-if="correct !== null" class="grid size-8 shrink-0 place-items-center rounded-md text-white" :class="correct ? 'bg-success' : 'bg-danger'">
        <Check v-if="correct" :size="14" />
        <X v-else :size="14" />
      </span>
    </div>

    <div v-if="revealed" class="mt-4 rounded-lg bg-bg-side p-4 text-center">
      <p class="text-[10px] text-ink-3">正确答案</p>
      <p class="mt-1 text-[20px] font-semibold text-accent-strong">{{ expected }}</p>
      <p v-if="exampleSegments.length > 0" class="mt-2 font-serif text-[13px] leading-6 text-ink-2 italic">
        <template v-for="(seg, idx) in exampleSegments" :key="idx">
          <span v-if="seg.masked" class="rounded bg-accent/15 px-1 font-semibold not-italic text-accent-strong">{{ seg.text }}</span>
          <template v-else>{{ seg.text }}</template>
        </template>
      </p>
    </div>

    <div v-if="!revealed" class="mt-5 flex justify-center gap-2">
      <button type="button" class="ghost-btn" @click="reveal">不记得了</button>
      <button type="button" class="primary-btn" :disabled="!answer.trim() || busy" @click="check">
        <Check :size="14" />检查答案
      </button>
    </div>

    <RatingRow v-if="revealed" :busy="busy" @rate="rate" />
  </div>
</template>
