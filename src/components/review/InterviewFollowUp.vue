<script setup lang="ts">
import { CircleCheck, LoaderCircle, MessageSquarePlus, Send, X } from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import * as backend from "../../api/backend";
import type { InterviewFollowUpTurn } from "../../domain/types";
import { resolveError } from "../../utils/errorMessage";
import CardMarkdown from "./CardMarkdown.vue";
import VoiceInputBar from "./VoiceInputBar.vue";

const MAX_TURNS = 2;

/**
 * 面试官追问组件（1~2 轮轻量深挖，纯内存态，不写盘、不改排期）。
 * 挂载在 AI 判定结果下方，帮面试备考者把二层原理与边界条件彻底答透。
 */
const props = defineProps<{
  cardId: string;
  initialAnswer: string;
  missingPoints: string[];
  hintPrompt?: string;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  /** 通知父卡片当前是否正在输入/交互追问，避免父卡片的 Space/1/2/3 快捷键误触。 */
  "active-change": [active: boolean];
}>();

interface DisplayTurn extends InterviewFollowUpTurn {
  focusPoint: string;
  isSolid: boolean;
  suggestedAnswer: string;
}

const turns = ref<DisplayTurn[]>([]);
const currentQuestion = ref("");
const currentFocus = ref("");
const draftAnswer = ref("");
const draftInput = ref<HTMLTextAreaElement | null>(null);
const loading = ref(false);
const errorMessage = ref("");

const canAskMore = computed(() => !loading.value && !currentQuestion.value && turns.value.length < MAX_TURNS);
const hasActiveDialog = computed(() => Boolean(currentQuestion.value || loading.value));

watch(hasActiveDialog, (active) => emit("active-change", active), { immediate: true });
watch(currentQuestion, (question) => {
  if (question && !props.suspended) {
    void nextTick(() => draftInput.value?.focus());
  }
});

/** 仅允许 Ctrl/Cmd+Enter 提交追问，避免中文输入法选词回车或换行误提交。 */
function handleFollowUpKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return;
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void submitFollowUpAnswer();
  }
}

/** 请求面试官生成下一道针对性二层追问。 */
async function askFollowUp(): Promise<void> {
  if (!canAskMore.value) return;
  loading.value = true;
  errorMessage.value = "";
  try {
    const result = await backend.interviewFollowUp({
      cardId: props.cardId,
      initialAnswer: props.initialAnswer,
      missingPoints: props.missingPoints,
      history: turns.value.map(({ question, userAnswer, feedback }) => ({ question, userAnswer, feedback })),
    });
    currentQuestion.value = result.followUpQuestion;
    currentFocus.value = result.focusPoint || "深入追问";
    draftAnswer.value = "";
  } catch (error) {
    errorMessage.value = resolveError(error);
  } finally {
    loading.value = false;
  }
}

/** 提交对当前追问的回答，获取面试官简明点评与参考思路。 */
async function submitFollowUpAnswer(): Promise<void> {
  const answer = draftAnswer.value.trim();
  if (!answer || !currentQuestion.value || loading.value) return;
  loading.value = true;
  errorMessage.value = "";
  try {
    const result = await backend.interviewFollowUp({
      cardId: props.cardId,
      initialAnswer: props.initialAnswer,
      missingPoints: props.missingPoints,
      history: turns.value.map(({ question, userAnswer, feedback }) => ({ question, userAnswer, feedback })),
      followUpAnswer: answer,
      currentFollowUpQuestion: currentQuestion.value,
    });
    turns.value.push({
      question: currentQuestion.value,
      focusPoint: currentFocus.value,
      userAnswer: answer,
      feedback: result.feedback,
      isSolid: Boolean(result.isSolid),
      suggestedAnswer: result.suggestedAnswer,
    });
    currentQuestion.value = "";
    currentFocus.value = "";
    draftAnswer.value = "";
  } catch (error) {
    errorMessage.value = resolveError(error);
  } finally {
    loading.value = false;
  }
}

/** 追问口述文本追加到当前回答框。 */
function appendVoiceTranscript(text: string): void {
  const existing = draftAnswer.value.trim();
  draftAnswer.value = existing ? `${existing} ${text}` : text;
}

/** 放弃当前未答追问，立即恢复外层快捷评分。 */
function dismissCurrent(): void {
  currentQuestion.value = "";
  currentFocus.value = "";
  draftAnswer.value = "";
  errorMessage.value = "";
}

/** 快捷键 F 在输入框外一键发起追问一层。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || !canAskMore.value || event.ctrlKey || event.metaKey || event.altKey) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) return;
  if (event.key.toLowerCase() === "f") {
    event.preventDefault();
    void askFollowUp();
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <section class="mt-3 space-y-2.5" aria-label="面试官追问">
    <!-- 已完成的追问历史（最多 2 轮，纯内存态） -->
    <div
      v-for="(turn, idx) in turns"
      :key="`fu-${idx}`"
      class="rounded-lg border border-hairline bg-bg-side/60 p-3.5 text-[12px]"
    >
      <div class="flex items-center justify-between gap-2">
        <span class="text-[11px] font-semibold text-accent-strong">追问 {{ idx + 1 }} · {{ turn.focusPoint }}</span>
        <span class="inline-flex items-center gap-1 text-[11px]" :class="turn.isSolid ? 'text-success' : 'text-warning'">
          <CircleCheck :size="12" />{{ turn.isSolid ? "回答扎实" : "可再补充" }}
        </span>
      </div>
      <div class="mt-1.5 text-ink">
        <CardMarkdown :text="turn.question" size="compact" />
      </div>
      <p class="mt-2 rounded bg-bg-paper px-2.5 py-1.5 text-[11px] text-ink-2">我的回答：{{ turn.userAnswer }}</p>
      <div class="mt-2 border-t border-hairline/70 pt-2 text-ink-2">
        <CardMarkdown :text="turn.feedback" size="compact" />
        <div v-if="turn.suggestedAnswer" class="mt-2 text-ink-3">
          <p class="mb-0.5 text-[10px] font-medium text-ink-2">参考思路</p>
          <CardMarkdown :text="turn.suggestedAnswer" size="compact" />
        </div>
      </div>
    </div>

    <div v-if="currentQuestion" class="rounded-lg border border-accent/50 bg-bg-side/70 p-4">
      <div class="flex items-center justify-between gap-2">
        <span class="rounded-full bg-accent/15 px-2 py-0.5 text-[10px] font-medium text-accent-strong">
          面试官追问 · {{ currentFocus }}
        </span>
        <button type="button" class="icon-btn !size-6" aria-label="跳过此追问" :disabled="loading" @click="dismissCurrent">
          <X :size="12" />
        </button>
      </div>
      <div class="mt-2 text-ink">
        <CardMarkdown :text="currentQuestion" size="compact" />
      </div>
      <textarea
        ref="draftInput"
        v-model="draftAnswer"
        class="field-textarea mt-3 !min-h-18 !text-[13px] !leading-5"
        :disabled="loading"
        placeholder="用自己的话回应追问（Ctrl+Enter 提交）…"
        @keydown="handleFollowUpKeydown"
      />
      <VoiceInputBar
        :disabled="loading"
        :suspended="suspended"
        :enable-shortcut="false"
        :hint-prompt="hintPrompt"
        @transcript="(text) => appendVoiceTranscript(text)"
      />
      <div class="mt-2.5 flex justify-end">
        <button
          type="button"
          class="primary-btn !h-8 !px-3.5 text-[12px]"
          :disabled="!draftAnswer.trim() || loading"
          @click="void submitFollowUpAnswer()"
        >
          <LoaderCircle v-if="loading" :size="12" class="animate-spin" />
          <Send v-else :size="12" />提交追问回答
        </button>
      </div>
    </div>

    <div v-else-if="canAskMore" class="flex items-center justify-center">
      <button
        type="button"
        class="ghost-btn border border-hairline text-[12px] text-ink-2 hover:border-accent hover:text-accent-strong"
        @click="void askFollowUp()"
      >
        <MessageSquarePlus :size="13" />
        {{ turns.length === 0 ? "追问一层" : "再追问一层" }}
        <kbd class="kbd ml-1 text-[10px]">F</kbd>
      </button>
    </div>

    <div v-if="loading && !currentQuestion" class="flex items-center justify-center gap-2 py-2 text-[12px] text-ink-3">
      <LoaderCircle :size="13" class="animate-spin text-accent-strong" />面试官正在构思追问…
    </div>

    <p v-if="errorMessage" class="text-center text-[11px] text-danger" role="alert">{{ errorMessage }}</p>
  </section>
</template>
