<script setup lang="ts">
import { AlertCircle, ChevronDown, ChevronUp, CircleCheck, LoaderCircle, Sparkles, Square, Volume2, X } from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import * as backend from "../../api/backend";
import { evaluateAnswer, voiceSettings } from "../../services/stores/reviewStore";
import { registerExternalSpeechStop, stopTextSpeech } from "../../services/textSpeech";
import { resolveError } from "../../utils/errorMessage";
import type { AiEvaluationResult, ReviewCard, ReviewRating } from "../../domain/types";
import CardMarkdown from "./CardMarkdown.vue";
import InterviewFollowUp from "./InterviewFollowUp.vue";
import RatingRow from "./RatingRow.vue";
import VoiceInputBar from "./VoiceInputBar.vue";
import RichText from "../agent/RichText.vue";

/**
 * AI 判定问答卡：支持键盘或语音口述（DeepSeek ASR / 本地 Whisper）作答、可选面试官语音读题、
 * 采分点对账、人机协同微调档位与 1~2 轮轻量面试官追问。
 * 本地作答与判定状态随卡片 :key 重建自动重置。
 */
const props = defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
  evaluate?: (cardId: string, answer: string, version: number) => Promise<AiEvaluationResult>;
  overrideRating?: (rating: ReviewRating) => Promise<void>;
}>();

const emit = defineEmits<{
  /** 判定完成：上抛结果用于统计，随后由父层进入下一张。 */
  result: [isCorrect: boolean];
  error: [message: string];
  next: [rating: ReviewRating];
}>();

type AiState = "idle" | "checking" | "correct" | "incorrect";
const answer = ref("");
const answerInput = ref<HTMLTextAreaElement | null>(null);
const state = ref<AiState>("idle");
const feedback = ref("");
const suggested = ref("");
const missingPoints = ref<string[]>([]);
const recordedRating = ref<ReviewRating | null>(null);
const applyingRating = ref(false);
const resultCollapsed = ref(false);
const followUpActive = ref(false);
const ttsLoading = ref(false);
const ttsPlaying = ref(false);
let ttsAudio: HTMLAudioElement | null = null;
const operationId = crypto.randomUUID();

/** 提取题干与采分点作为语音识别术语提示（帮助中英专有名词识别）。 */
const voiceHintPrompt = computed(() => [props.card.front, ...props.card.rubricPoints].join(" ").slice(0, 180));

/** 归一化采分点文案用于比对哪些参考要点已命中。 */
function normalizePoint(value: string): string {
  return value.trim().toLowerCase().replace(/[\s，。、,.；;：:！!？?]/g, "");
}

/** 根据卡片参考要点与 AI 遗漏清单，拆出“已命中”与“遗漏”用于可视化对账。 */
const matchedPoints = computed<string[]>(() => {
  if (state.value !== "correct" && state.value !== "incorrect") return [];
  if (props.card.rubricPoints.length === 0) return [];
  if (state.value === "correct" && missingPoints.value.length === 0) return props.card.rubricPoints;
  const missingSet = new Set(missingPoints.value.map(normalizePoint));
  return props.card.rubricPoints.filter((point) => {
    const key = normalizePoint(point);
    return key.length > 0 && !missingSet.has(key);
  });
});

/** 结合判定结果与采分点覆盖度给出推荐档位：答出部分要点推荐「困难」，避免非黑即白。 */
const recommendedRating = computed<ReviewRating>(() => {
  if (state.value === "correct") return "good";
  if (
    props.card.rubricPoints.length >= 2
    && matchedPoints.value.length > 0
    && missingPoints.value.length > 0
  ) {
    return "hard";
  }
  return "again";
});

/** 追加语音转写片段；若用户开启「转写后自动提交」且本次为手动结束段则直接提交判定。 */
function handleVoiceTranscript(text: string, isFinal: boolean): void {
  const existing = answer.value.trim();
  answer.value = existing ? `${existing} ${text}` : text;
  if (isFinal && voiceSettings.value.autoSubmitAfterVoice && state.value === "idle" && answer.value.trim()) {
    void submit();
  }
}

/** 停止当前正在播放的读题音频。 */
function stopTts(): void {
  if (ttsAudio) {
    ttsAudio.pause();
    ttsAudio.currentTime = 0;
    ttsAudio = null;
  }
  ttsPlaying.value = false;
}

/** 调用 DeepSeek TTS 朗读当前题目，再次点击可停止播放。 */
async function toggleReadQuestion(): Promise<void> {
  if (ttsPlaying.value) {
    stopTts();
    return;
  }
  if (ttsLoading.value) return;
  // 与笔记划选朗读互斥，避免两路语音同时播放。
  stopTextSpeech();
  ttsLoading.value = true;
  try {
    const dataUrl = await backend.synthesizeInterviewSpeech(props.card.front);
    const audio = new Audio(dataUrl);
    ttsAudio = audio;
    audio.onended = () => {
      ttsPlaying.value = false;
      ttsAudio = null;
    };
    audio.onerror = () => {
      ttsPlaying.value = false;
      ttsAudio = null;
    };
    ttsPlaying.value = true;
    await audio.play();
  } catch (error) {
    stopTts();
    emit("error", resolveError(error));
  } finally {
    ttsLoading.value = false;
  }
}

/** 提交 AI 判定。 */
async function submit(): Promise<void> {
  if (!answer.value.trim() || state.value === "checking" || props.busy) {
    return;
  }
  stopTts();
  state.value = "checking";
  try {
    const result = props.evaluate
      ? await props.evaluate(props.card.id, answer.value, props.card.version)
      : await evaluateAnswer(props.card.id, answer.value, props.card.version, operationId, props.card.revision);
    state.value = result.isCorrect ? "correct" : "incorrect";
    feedback.value = result.feedback;
    suggested.value = result.suggestedAnswer;
    missingPoints.value = result.missingPoints ?? [];
    recordedRating.value = result.isCorrect ? "good" : "again";
    emit("result", result.isCorrect);
  } catch (error) {
    state.value = "idle";
    emit("error", resolveError(error));
  }
}

/** 确认或微调最终档位后进入下一题：所选档位与已提交档位不同时再调后端原位重算。 */
async function confirmRating(rating: ReviewRating): Promise<void> {
  if (applyingRating.value || props.busy) return;
  if (props.overrideRating && recordedRating.value && rating !== recordedRating.value) {
    applyingRating.value = true;
    try {
      await props.overrideRating(rating);
      recordedRating.value = rating;
    } catch (error) {
      emit("error", resolveError(error));
      return;
    } finally {
      applyingRating.value = false;
    }
  }
  emit("next", rating);
}

/** 空格快捷采纳推荐档位并进入下一题。 */
function acceptRecommended(): void {
  void confirmRating(recommendedRating.value);
}

/** AI 判定卡键盘：判定完成后空格采纳推荐进入下一题，1/2/3 微调档位；追问激活或输入框内不拦截。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || props.busy || applyingRating.value || followUpActive.value) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (state.value !== "correct" && state.value !== "incorrect") {
    return;
  }
  if (event.key === " ") {
    event.preventDefault();
    acceptRecommended();
    return;
  }
  if (["1", "2", "3"].includes(event.key)) {
    event.preventDefault();
    void confirmRating(event.key === "1" ? "again" : event.key === "2" ? "hard" : "good");
  }
}

/** 快捷键 Ctrl/Cmd+Enter 提交，避免中文输入法选词回车或换行误提交。 */
function handleAnswerKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return;
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    void submit();
  }
}

let unregisterSpeechStop: (() => void) | null = null;
onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
  unregisterSpeechStop = registerExternalSpeechStop(stopTts);
  if (!props.suspended) {
    void nextTick(() => answerInput.value?.focus());
  }
});
onBeforeUnmount(() => {
  unregisterSpeechStop?.();
  unregisterSpeechStop = null;
  stopTts();
  window.removeEventListener("keydown", handleKeydown);
});
</script>

<template>
  <div class="text-center">
    <div class="flex items-center justify-center gap-2">
      <p class="card-kind text-[11px] tracking-wide text-ink-3 uppercase">AI 问答</p>
      <button
        v-if="voiceSettings.ttsEnabled"
        type="button"
        class="ghost-btn !h-6 !px-2 text-[11px] text-ink-3 hover:text-accent-strong"
        :disabled="ttsLoading"
        :aria-label="ttsPlaying ? '停止读题' : '语音读题'"
        @click="void toggleReadQuestion()"
      >
        <LoaderCircle v-if="ttsLoading" :size="12" class="animate-spin" />
        <Square v-else-if="ttsPlaying" :size="11" />
        <Volume2 v-else :size="13" />
        {{ ttsPlaying ? "停止" : "读题" }}
      </button>
    </div>
    <div class="mt-3">
      <CardMarkdown :text="card.front" align="center" size="title" />
    </div>
  </div>

  <div class="mt-6">
    <textarea
      ref="answerInput"
      v-model="answer"
      class="field-textarea !min-h-24 !text-[14px] !leading-6"
      :disabled="state === 'checking' || state === 'correct' || state === 'incorrect'"
      placeholder="在这里写下你的回答（Ctrl+Enter 提交），或点击下方语音口述…"
      @keydown="handleAnswerKeydown"
    />
    <VoiceInputBar
      v-if="state === 'idle'"
      :disabled="busy"
      :suspended="suspended"
      :hint-prompt="voiceHintPrompt"
      @transcript="handleVoiceTranscript"
    />

    <div v-if="state === 'checking'" class="mt-3 flex items-center justify-center gap-2 text-[12px] text-ink-3">
      <LoaderCircle :size="14" class="animate-spin text-accent-strong" />AI 正在判定…
    </div>
    <div
      v-else-if="state === 'correct' || state === 'incorrect'"
      class="mt-4 rounded-lg border p-4"
      :class="state === 'correct' ? 'border-success/50 bg-success/8' : 'border-danger/50 bg-danger/8'"
    >
      <div class="flex items-center justify-between gap-2">
        <p class="flex items-center gap-1.5 text-[13px] font-semibold" :class="state === 'correct' ? 'text-success' : 'text-danger'">
          <CircleCheck v-if="state === 'correct'" :size="15" />
          <X v-else :size="15" />
          {{ state === 'correct' ? '判定：正确' : '判定：还不完整' }}
        </p>
        <button
          type="button"
          class="ghost-btn !h-6 !px-2 text-[11px] text-ink-3 hover:text-ink"
          :aria-expanded="!resultCollapsed"
          @click="resultCollapsed = !resultCollapsed"
        >
          <ChevronDown v-if="resultCollapsed" :size="13" />
          <ChevronUp v-else :size="13" />
          {{ resultCollapsed ? "展开" : "收起" }}
        </button>
      </div>

      <div v-if="!resultCollapsed">
        <div class="mt-2 text-ink-2">
          <CardMarkdown :text="feedback" size="compact" />
        </div>

        <!-- 采分点对账：使用 RichText 渲染行内代码与公式，直观列出遗漏与已命中要点 -->
        <div v-if="missingPoints.length > 0 || matchedPoints.length > 0" class="mt-3 space-y-2 border-t border-hairline/70 pt-3">
          <div v-if="missingPoints.length > 0">
            <p class="flex items-center gap-1 text-[11px] font-semibold text-danger">
              <AlertCircle :size="12" />遗漏要点（{{ missingPoints.length }}）
            </p>
            <ul class="mt-1 list-disc space-y-1 pl-4 text-[12px] leading-5 text-ink-2">
              <li v-for="(point, idx) in missingPoints" :key="`miss-${idx}`">
                <RichText :text="point" />
              </li>
            </ul>
          </div>
          <div v-if="matchedPoints.length > 0">
            <p class="flex items-center gap-1 text-[11px] font-semibold text-success">
              <CircleCheck :size="12" />已命中要点（{{ matchedPoints.length }}）
            </p>
            <ul class="mt-1 list-disc space-y-1 pl-4 text-[12px] leading-5 text-ink-2">
              <li v-for="(point, idx) in matchedPoints" :key="`hit-${idx}`">
                <RichText :text="point" />
              </li>
            </ul>
          </div>
        </div>

        <div v-if="suggested" class="mt-3 border-t border-hairline/70 pt-3 text-ink-2">
          <p class="mb-1 text-[11px] font-medium text-ink">参考答案</p>
          <CardMarkdown :text="suggested" size="compact" />
        </div>
      </div>
    </div>

    <!-- 面试官追问一层（纯内存轻量深挖，不改写卡片排期） -->
    <InterviewFollowUp
      v-if="state === 'correct' || state === 'incorrect'"
      :card-id="card.id"
      :initial-answer="answer"
      :missing-points="missingPoints"
      :hint-prompt="voiceHintPrompt"
      :suspended="suspended"
      @active-change="followUpActive = $event"
    />

    <div v-if="state === 'idle'" class="mt-4 flex justify-center">
      <button type="button" class="primary-btn !h-10 !px-6" :disabled="!answer.trim() || busy" @click="submit">
        <Sparkles :size="14" />提交判定
      </button>
    </div>
    <template v-else-if="state === 'correct' || state === 'incorrect'">
      <RatingRow
        v-if="overrideRating"
        :busy="busy || applyingRating"
        :recommended="recommendedRating"
        @rate="confirmRating"
      />
      <div v-else class="mt-4 flex justify-center">
        <button type="button" class="primary-btn !h-10 !px-6" :disabled="busy || applyingRating" @click="acceptRecommended">
          下一题 <kbd class="kbd ml-1 !border-transparent !bg-white/20 !text-white">空格</kbd>
        </button>
      </div>
    </template>
  </div>
</template>
