<script setup lang="ts">
import { Volume2 } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import * as backend from "../../api/backend";
import { maskWordInExample } from "../../domain/dictationHint";
import { extractDictionaryBadges, parseExchange } from "../../domain/dictionaryMeta";
import type { DictionaryEntry, ReviewCard } from "../../domain/types";
import { synthesizeSpeech } from "../../services/stores/reviewStore";
import RatingRow from "./RatingRow.vue";

/**
 * 单词认词速刷卡（英 → 中）：面向阅读词汇大盘速刷，降低非写作词的认知负荷。
 * 正面展示英文词、音标、发音与语境例句，空格翻转看中文释义及 ECDICT 词形元数据，1/2/3 极速自评。
 */
const props = defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  rate: [rating: "again" | "hard" | "good"];
}>();

const revealed = ref(false);
const speaking = ref(false);
const dictEntry = ref<DictionaryEntry | null>(null);
let disposed = false;

const exampleSegments = computed(() => maskWordInExample(props.card.example, props.card.back, props.card.aliases));
const badges = computed(() => extractDictionaryBadges(dictEntry.value));
const exchanges = computed(() => parseExchange(dictEntry.value?.exchange));

/** 翻开背面：展示中文释义，同时静默补充 ECDICT 词形与星级信息。 */
function reveal(): void {
  if (revealed.value) return;
  revealed.value = true;
  if (!dictEntry.value && props.card.back.trim()) {
    void backend.lookupDictionaryWord(props.card.back)
      .then((entry) => {
        if (!disposed) dictEntry.value = entry;
      })
      .catch(() => {
        // 词典仅为辅助参考，查询失败静默忽略。
      });
  }
}

/** 朗读英文单词：优先后端合成，失败回退浏览器 TTS。 */
async function speak(): Promise<void> {
  if (speaking.value) return;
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
  if (typeof window.speechSynthesis === "undefined") {
    speaking.value = false;
    return;
  }
  const utterance = new SpeechSynthesisUtterance(props.card.back);
  utterance.lang = "en-US";
  utterance.onend = () => { speaking.value = false; };
  utterance.onerror = () => { speaking.value = false; };
  window.speechSynthesis.speak(utterance);
}

/** 认词卡键盘：空格翻面，P 听发音，翻面后 1/2/3 自评。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || props.busy) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (event.key === " ") {
    event.preventDefault();
    if (!revealed.value) reveal();
    return;
  }
  if (event.key.toLowerCase() === "p" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    void speak();
    return;
  }
  if (["1", "2", "3"].includes(event.key) && revealed.value) {
    emit("rate", event.key === "1" ? "again" : event.key === "2" ? "hard" : "good");
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener("keydown", handleKeydown);
  window.speechSynthesis?.cancel();
});
</script>

<template>
  <div class="text-center">
    <p class="card-kind text-[11px] tracking-wide text-ink-3 uppercase">认词</p>
    <h2 class="mt-4 text-[30px] leading-tight font-semibold tracking-wide text-ink">{{ card.back }}</h2>
    <p v-if="card.detail" class="mt-2 font-mono text-[13px] text-ink-3">{{ card.detail }}</p>

    <div class="mt-3 flex justify-center">
      <button type="button" class="ghost-btn" :disabled="speaking" @click="speak">
        <Volume2 :size="14" />{{ speaking ? "朗读中…" : "听发音" }} <kbd class="kbd ml-0.5">P</kbd>
      </button>
    </div>

    <p
      v-if="exampleSegments.length > 0"
      class="mx-auto mt-4 max-w-[520px] rounded-lg bg-bg-side/70 px-4 py-2.5 font-serif text-[14px] leading-6 text-ink-2 italic"
    >
      <template v-for="(seg, idx) in exampleSegments" :key="idx">
        <span v-if="seg.masked" class="rounded bg-accent/15 px-1 font-semibold not-italic text-accent-strong">{{ seg.text }}</span>
        <template v-else>{{ seg.text }}</template>
      </template>
    </p>
  </div>

  <div v-if="revealed" class="mt-7 rounded-lg bg-bg-side p-5 text-center">
    <p class="text-[10px] font-medium tracking-wide text-accent-strong">中文释义</p>
    <p class="mt-2 whitespace-pre-wrap text-[17px] leading-7 font-medium text-ink">{{ card.front }}</p>
    <p v-if="card.aliases.length > 0" class="mt-2 text-[12px] text-ink-3">
      可接受拼写：{{ card.aliases.join(" / ") }}
    </p>
    <div v-if="badges.length > 0" class="mt-3 flex flex-wrap justify-center gap-1.5">
      <span
        v-for="badge in badges"
        :key="badge"
        class="rounded-full bg-bg-paper px-2 py-0.5 text-[10px] font-medium text-ink-2 ring-1 ring-hairline"
      >{{ badge }}</span>
    </div>
    <p v-if="exchanges.length > 0" class="mt-2.5 text-[11px] leading-5 text-ink-3">
      {{ exchanges.map((item) => `${item.label} ${item.value}`).join(" · ") }}
    </p>
  </div>
  <div v-else class="mt-8 flex justify-center">
    <button type="button" class="primary-btn !h-10 !px-6" @click="reveal">
      显示释义 <kbd class="kbd ml-1 !border-transparent !bg-white/20 !text-white">空格</kbd>
    </button>
  </div>

  <RatingRow v-if="revealed" :busy="busy" @rate="emit('rate', $event)" />
</template>
