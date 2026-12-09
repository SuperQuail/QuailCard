<script setup lang="ts">
import { LoaderCircle, Mic, Square, X } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted } from "vue";
import { useVoiceRecorder } from "../../composables/useVoiceRecorder";
import { MAX_RECORD_SECONDS } from "../../domain/wavEncoder";

/**
 * 语音口述输入条：支持点击启停或长按 Alt+Space 录音，录音期间展示实时 12 柱音量波形
 * 与 120 秒切段续录提示，识别结果通过 transcript 事件追加到调用方输入框。
 */
const props = withDefaults(defineProps<{
  disabled?: boolean;
  suspended?: boolean;
  /** 禁用 Alt+Space 全局按住说话（避免同屏多个语音条争抢快捷键）。 */
  enableShortcut?: boolean;
  /** 可选术语提示，提高专业词汇识别率。 */
  hintPrompt?: string;
}>(), {
  disabled: false,
  suspended: false,
  enableShortcut: true,
  hintPrompt: "",
});

const emit = defineEmits<{
  transcript: [text: string, isFinal: boolean];
}>();

const {
  recording,
  transcribing,
  elapsedSeconds,
  warningNearLimit,
  levels,
  errorMessage,
  start,
  stop,
  cancel,
} = useVoiceRecorder({
  hintPrompt: () => props.hintPrompt,
  onTranscript: (text, isFinal) => emit("transcript", text, isFinal),
});

let holdingShortcut = false;

/** 格式化录音时长为 m:ss。 */
const formattedElapsed = computed(() => {
  const m = Math.floor(elapsedSeconds.value / 60);
  const s = String(elapsedSeconds.value % 60).padStart(2, "0");
  return `${m}:${s}`;
});

const maxDurationLabel = computed(() => `${Math.floor(MAX_RECORD_SECONDS / 60)}:00`);

/** Alt+Space 按住说话，松手自动结束并转写。 */
function handleKeydown(event: KeyboardEvent): void {
  if (!props.enableShortcut || props.disabled || props.suspended || event.repeat) return;
  if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "Space") {
    event.preventDefault();
    holdingShortcut = true;
    if (!recording.value) void start();
  }
}

/** 松开空格或 Alt 键时结束按住说话。 */
function handleKeyup(event: KeyboardEvent): void {
  if (!holdingShortcut) return;
  if (event.code === "Space" || event.key === "Alt") {
    holdingShortcut = false;
    if (recording.value) void stop();
  }
}

/** 窗口失焦时兜底结束按住说话，防止系统菜单（如 Windows Alt+Space）吞掉 keyup 导致录音卡死。 */
function handleWindowBlur(): void {
  if (!holdingShortcut) return;
  holdingShortcut = false;
  if (recording.value) void stop();
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
  window.addEventListener("keyup", handleKeyup);
  window.addEventListener("blur", handleWindowBlur);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  window.removeEventListener("keyup", handleKeyup);
  window.removeEventListener("blur", handleWindowBlur);
});
</script>

<template>
  <div class="mt-2">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div v-if="!recording" class="flex items-center gap-2">
        <button
          type="button"
          class="ghost-btn !h-7 border border-hairline !px-2.5 text-[11px] text-ink-2 hover:border-accent hover:text-accent-strong"
          :disabled="disabled"
          aria-label="语音口述作答"
          @click="void start()"
        >
          <Mic :size="13" />语音口述
          <kbd v-if="enableShortcut" class="kbd ml-0.5 text-[9px]">Alt+空格</kbd>
        </button>
        <span v-if="transcribing" class="inline-flex items-center gap-1.5 text-[11px] text-ink-3" aria-live="polite">
          <LoaderCircle :size="12" class="animate-spin text-accent-strong" />正在识别语音…
        </span>
      </div>

      <div
        v-else
        class="flex flex-1 flex-wrap items-center gap-2.5 rounded-lg border border-accent/50 bg-accent/8 px-3 py-1.5"
        role="status"
        aria-live="polite"
      >
        <span class="size-2 shrink-0 animate-pulse rounded-full bg-danger" aria-hidden="true" />
        <div class="flex h-5 items-end gap-0.5" aria-label="实时音量波形">
          <span
            v-for="(level, idx) in levels"
            :key="idx"
            class="w-1 rounded-full bg-accent transition-all duration-75"
            :style="{ height: `${Math.round(level * 18)}px` }"
          />
        </div>
        <span class="text-[11px] font-medium tabular-nums" :class="warningNearLimit ? 'text-warning' : 'text-ink-2'">
          {{ formattedElapsed }} / {{ maxDurationLabel }}
        </span>
        <span v-if="warningNearLimit" class="text-[10px] text-warning">满 2 分钟将自动切段转写并续录</span>
        <div class="ml-auto flex items-center gap-1">
          <button
            type="button"
            class="primary-btn !h-6 !px-2.5 text-[11px]"
            aria-label="结束录音并转写"
            @click="void stop()"
          >
            <Square :size="10" />完成转写
          </button>
          <button
            type="button"
            class="icon-btn !size-6"
            aria-label="取消录音"
            title="取消本次录音"
            @click="cancel"
          >
            <X :size="12" />
          </button>
        </div>
      </div>
    </div>

    <p v-if="errorMessage" class="mt-1.5 text-[11px] text-danger" role="alert">{{ errorMessage }}</p>
  </div>
</template>
