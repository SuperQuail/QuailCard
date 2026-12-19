<script setup lang="ts">
import { LoaderCircle, Pause, Play, SkipBack, SkipForward, Square } from "@lucide/vue";
import { ref, watch } from "vue";
import {
  continueTextSpeech, moveTextSpeech, pauseTextSpeech, resumeTextSpeech, retryTextSpeech,
  setTextSpeechRate, stopTextSpeech, textSpeechState as speech,
} from "../services/textSpeech";

defineProps<{ owner: symbol }>();
const transcript = ref<HTMLElement | null>(null);
const labels = {
  idle: "", loading: "正在合成", playing: "朗读中", paused: "已暂停", error: "朗读失败", waiting: "本批已读完",
};

/** 相邻两段可能内容完全相同，切段时仍要回到原文开头。 */
watch(() => speech.value.currentIndex, () => {
  if (transcript.value) transcript.value.scrollTop = 0;
}, { flush: "post" });

/** 只把选择器中的数值交给服务校验。 */
function changeRate(event: Event): void {
  setTextSpeechRate(Number((event.target as HTMLSelectElement).value));
}
</script>

<template>
  <Teleport to="body">
    <section v-if="speech.owner === owner && speech.status !== 'idle'"
      class="qc-speech-player modal-panel fixed bottom-5 left-1/2 z-50 w-[390px] max-w-[calc(100vw-24px)] -translate-x-1/2 p-3 text-xs text-ink-2 shadow-lg"
      aria-label="朗读播放器" @mousedown.stop @mouseup.stop>
      <div class="flex flex-wrap items-center gap-1">
        <span class="mr-auto flex items-center gap-1 tabular-nums" role="status">
          <LoaderCircle v-if="speech.status === 'loading'" :size="13" class="animate-spin text-accent-strong" />
          {{ labels[speech.status] }} · {{ speech.currentIndex }}/{{ speech.totalChunks }}
        </span>
        <select class="rounded-md bg-bg-paper px-1 py-1 text-ink-2" aria-label="朗读倍速" :value="speech.rate" @change="changeRate">
          <option v-for="rate in [0.75, 1, 1.25, 1.5, 2]" :key="rate" :value="rate">{{ rate }}×</option>
        </select>
        <button type="button" class="icon-btn" title="上一段" aria-label="上一段" :disabled="speech.currentIndex === 1" @click="moveTextSpeech(-1)">
          <SkipBack :size="14" />
        </button>
        <button v-if="speech.status === 'playing'" type="button" class="icon-btn" title="暂停朗读" aria-label="暂停朗读" @click="pauseTextSpeech()">
          <Pause :size="14" />
        </button>
        <button v-if="speech.status === 'paused'" type="button" class="icon-btn" title="继续朗读" aria-label="继续朗读" @click="resumeTextSpeech()">
          <Play :size="14" />
        </button>
        <button type="button" class="icon-btn" title="下一段" aria-label="下一段" :disabled="speech.currentIndex === speech.totalChunks" @click="moveTextSpeech(1)">
          <SkipForward :size="14" />
        </button>
        <button type="button" class="icon-btn" title="停止朗读" aria-label="停止朗读" @click="stopTextSpeech(owner)">
          <Square :size="13" />
        </button>
      </div>
      <progress class="my-2 block h-1 w-full accent-accent-strong" aria-label="本批朗读进度" :value="speech.progress" max="1" />
      <p ref="transcript" class="max-h-16 overflow-y-auto whitespace-pre-wrap break-words leading-5 text-ink" aria-label="当前段原文"><mark class="rounded-sm bg-accent-soft text-ink">{{ speech.currentText }}</mark></p>
      <div v-if="speech.status === 'error'" class="mt-2 flex items-center justify-between gap-2">
        <span role="alert" class="text-danger">{{ speech.error }}</span>
        <button type="button" class="ghost-btn shrink-0" @click="retryTextSpeech()">重试本段</button>
      </div>
      <div v-if="speech.hasMore" class="mt-2 flex items-center justify-between gap-2 text-[11px] text-ink-3">
        每批最多 6,000 字，余文需确认后朗读
        <button v-if="speech.status === 'waiting'" type="button" class="ghost-btn shrink-0 !text-accent-strong" @click="continueTextSpeech()">继续余文</button>
      </div>
    </section>
  </Teleport>
</template>
