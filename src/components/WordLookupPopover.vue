<script setup lang="ts">
import { BookOpen, Check, LoaderCircle, Plus, Volume2, X } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import * as backend from "../api/backend";
import { extractDictionaryBadges, formatDictionaryMeaning, parseExchange } from "../domain/dictionaryMeta";
import type { AppendWordGroupResult, DictionaryEntry } from "../domain/types";
import { normalizePhonetic } from "../domain/wordGroup";
import { synthesizeSpeech } from "../services/stores/reviewStore";
import { resolveError } from "../utils/errorMessage";

/**
 * 笔记划词查词与一键收词浮窗：
 * - 查询内置 ECDICT 展示音标、发音、柯林斯/牛津核心标签、中文释义与词形变化；
 * - 支持将当前生词直接追加到已有 .qword 单词组或自动新建的「生词本.qword」。
 */
const props = defineProps<{
  word: string;
  x: number;
  y: number;
  wordGroups: Array<{ path: string; title: string }>;
  defaultFolder: string;
  example?: string;
  /** 测试可注入自定义查词与追加回调，缺省走后端 API。 */
  lookupWord?: (word: string) => Promise<DictionaryEntry | null>;
  appendEntry?: typeof backend.appendWordGroupEntry;
}>();

const emit = defineEmits<{
  close: [];
  added: [result: AppendWordGroupResult];
}>();

const loading = ref(false);
const saving = ref(false);
const speaking = ref(false);
const error = ref("");
const entry = ref<DictionaryEntry | null>(null);
const customMeaning = ref("");
const includeExample = ref(Boolean(props.example?.trim()));
const selectedTarget = ref(props.wordGroups[0]?.path ?? "");
const addedMessage = ref("");
let disposed = false;

/** 切换目标单词组时重置已加入提示，允许将同一词收入多个单词组。 */
watch(selectedTarget, () => {
  addedMessage.value = "";
  error.value = "";
});

const phonetic = computed(() => normalizePhonetic(entry.value?.phonetic ?? ""));
const dictMeaning = computed(() => formatDictionaryMeaning(entry.value?.translation));
const badges = computed(() => extractDictionaryBadges(entry.value));
const exchanges = computed(() => parseExchange(entry.value?.exchange));
const effectiveMeaning = computed(() => dictMeaning.value || customMeaning.value.trim());

/** 由视口单位实时约束浮窗，缩小窗口或释义变长时仍能滚动到收词按钮。 */
const popoverStyle = computed(() => ({
  '--lookup-left': `${props.x - 160}px`,
  '--lookup-top': `${props.y + 10}px`,
}));

/** 查询当前划选单词的 ECDICT 词条。 */
async function load(): Promise<void> {
  loading.value = true;
  error.value = "";
  addedMessage.value = "";
  entry.value = null;
  customMeaning.value = "";
  try {
    const fetcher = props.lookupWord ?? ((word: string) => backend.lookupDictionaryWord(word));
    const result = await fetcher(props.word);
    if (!disposed) entry.value = result;
  } catch (err) {
    if (!disposed) error.value = resolveError(err);
  } finally {
    if (!disposed) loading.value = false;
  }
}

/** 朗读当前划选英文词。 */
async function speak(): Promise<void> {
  if (speaking.value) return;
  speaking.value = true;
  try {
    const dataUrl = await synthesizeSpeech(props.word);
    if (dataUrl) {
      await new Audio(dataUrl).play();
      speaking.value = false;
      return;
    }
  } catch {
    // 后端合成失败时回退浏览器 TTS。
  }
  if (typeof window.speechSynthesis === "undefined") {
    speaking.value = false;
    return;
  }
  const utterance = new SpeechSynthesisUtterance(props.word);
  utterance.lang = "en-US";
  utterance.onend = () => { speaking.value = false; };
  utterance.onerror = () => { speaking.value = false; };
  window.speechSynthesis.speak(utterance);
}

/** 将单词安全追加到选定的 .qword 单词组（或默认「生词本.qword」）。 */
async function collectWord(): Promise<void> {
  if (saving.value || !props.word.trim()) return;
  saving.value = true;
  error.value = "";
  try {
    const submitter = props.appendEntry ?? backend.appendWordGroupEntry;
    const result = await submitter({
      targetPath: selectedTarget.value || null,
      folder: props.defaultFolder,
      word: entry.value?.word?.trim() || props.word.trim(),
      phonetic: phonetic.value,
      meaning: effectiveMeaning.value,
      example: includeExample.value ? (props.example ?? "").trim() : "",
    });
    addedMessage.value = result.duplicate
      ? `已在「${result.title}」中`
      : `已加入「${result.title}」`;
    emit("added", result);
  } catch (err) {
    error.value = resolveError(err);
  } finally {
    saving.value = false;
  }
}

/** Esc 快捷关闭查词浮窗。 */
function handleKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape" && !event.isComposing) {
    event.preventDefault();
    event.stopPropagation();
    emit("close");
  }
}

watch(() => props.word, () => void load(), { immediate: true });
onMounted(() => window.addEventListener("keydown", handleKeydown, true));
onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener("keydown", handleKeydown, true);
  window.speechSynthesis?.cancel();
});
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-70" @mousedown="emit('close')" />
    <section
      class="lookup-panel modal-panel soft-scrollbar fixed z-80 p-3.5 text-[12px] shadow-xl"
      :style="popoverStyle"
      aria-label="划词查词"
      @mousedown.stop
    >
      <header class="flex items-start justify-between gap-2">
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-1.5">
            <BookOpen :size="14" class="shrink-0 text-accent-strong" />
            <h3 class="truncate text-[15px] font-semibold text-ink">{{ entry?.word || word }}</h3>
            <span v-if="phonetic" class="font-mono text-[11px] text-ink-3">{{ phonetic }}</span>
            <button
              type="button"
              class="icon-btn !size-6"
              title="朗读发音"
              aria-label="朗读发音"
              :disabled="speaking"
              @click="speak"
            >
              <Volume2 :size="13" />
            </button>
          </div>
          <div v-if="badges.length > 0" class="mt-1.5 flex flex-wrap gap-1">
            <span
              v-for="badge in badges"
              :key="badge"
              class="rounded-full bg-bg-side px-2 py-0.5 text-[10px] font-medium text-ink-2"
            >{{ badge }}</span>
          </div>
        </div>
        <button type="button" class="icon-btn !size-6 shrink-0" aria-label="关闭查词" @click="emit('close')">
          <X :size="13" />
        </button>
      </header>

      <div v-if="loading" class="flex items-center justify-center gap-2 py-6 text-ink-3">
        <LoaderCircle :size="14" class="animate-spin text-accent-strong" />正在查词…
      </div>

      <div v-else class="mt-2.5 space-y-2.5">
        <p v-if="dictMeaning" class="max-h-28 overflow-y-auto whitespace-pre-wrap leading-5 text-ink-2">
          {{ dictMeaning }}
        </p>
        <div v-else class="space-y-1.5">
          <p class="text-[11px] text-ink-3">ECDICT 未收录该词，可手填释义后加入单词组：</p>
          <input
            v-model="customMeaning"
            class="field-input !h-8 !text-[12px]"
            placeholder="输入中文释义（可选）"
            aria-label="手填释义"
          />
        </div>

        <p v-if="exchanges.length > 0" class="text-[11px] leading-4 text-ink-3">
          {{ exchanges.map((item) => `${item.label} ${item.value}`).join(" · ") }}
        </p>

        <label v-if="example?.trim()" class="flex items-start gap-1.5 rounded-md bg-bg-side/70 px-2.5 py-1.5 text-[11px] text-ink-3">
          <input v-model="includeExample" type="checkbox" class="mt-0.5 shrink-0 accent-accent" />
          <span class="line-clamp-2 italic">附带原文例句：{{ example.trim() }}</span>
        </label>

        <p v-if="error" class="text-[11px] text-danger">{{ error }}</p>

        <div class="flex flex-wrap items-center gap-1.5 border-t border-hairline pt-2.5">
          <select
            v-model="selectedTarget"
            class="field-input !h-8 min-w-0 flex-[1_1_105px] !text-[11px]"
            aria-label="目标单词组"
          >
            <option v-for="group in wordGroups" :key="group.path" :value="group.path">
              {{ group.title }}
            </option>
            <option value="">生词本（自动新建或复用）</option>
          </select>
          <button
            type="button"
            class="primary-btn !h-8 min-w-0 max-w-full !px-3 !text-[11px]"
            :title="addedMessage || undefined"
            :disabled="saving || Boolean(addedMessage)"
            @click="collectWord"
          >
            <Check v-if="addedMessage" :size="13" />
            <Plus v-else :size="13" />
            <span class="truncate">{{ addedMessage || (saving ? "加入中…" : "加入单词组") }}</span>
          </button>
        </div>
      </div>
    </section>
  </Teleport>
</template>

<style scoped>
.lookup-panel {
  --top: clamp(12px, var(--lookup-top), var(--qc-vv-height, 100dvh) - 332px);
  top: var(--top);
  left: clamp(12px, var(--lookup-left), 100vw - 332px);
  width: min(320px, 100vw - 24px);
  max-height: calc(var(--qc-vv-height, 100dvh) - var(--top) - 12px);
  overflow-y: auto;
  overflow-wrap: anywhere;
}
</style>
