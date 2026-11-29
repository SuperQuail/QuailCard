<script setup lang="ts">
import { BookOpen, LoaderCircle, X } from "@lucide/vue";
import { computed, nextTick, ref, watch } from "vue";
import * as backend from "../../api/backend";
import { parseCardDeck, type DeckCardEntry } from "../../domain/cardDeck";
import { documentTitleOf, isCardDeckPath, isWordGroupPath } from "../../domain/documentKind";
import type { CardSource } from "../../domain/types";
import { resolveError } from "../../utils/errorMessage";

/**
 * 复习原文抽屉：只读预览当前卡片所在文档上下文并高亮来源锚点。
 *
 * 契约：前端不直接访问磁盘，通过 backend.readNote 拉取只读正文；
 * 按 UTF-16 锚点精准定位，偏移漂移时降级按 excerpt / sourceRef 查找；
 * 单词组（.qword）与独立卡组（.qdeck）解析为可读卡片条目列表并高亮当前卡。
 */
const props = defineProps<{
  open: boolean;
  notePath: string;
  source?: CardSource | null;
  sourceRef?: string;
  cardId: string;
}>();

const emit = defineEmits<{ close: [] }>();

const loading = ref(false);
const error = ref("");
const content = ref("");
const loadedPath = ref("");
const highlightEl = ref<HTMLElement | null>(null);

const isWordGroup = computed(() => isWordGroupPath(props.notePath));
const isCardDeck = computed(() => isCardDeckPath(props.notePath));
const title = computed(() => documentTitleOf(props.notePath));

interface WordGroupEntry {
  id?: string;
  word?: string;
  phonetic?: string;
  meaning?: string;
  example?: string;
}

/** 单词组 JSON 解析为可读词条列表，仅用于只读上下文浏览。 */
const wordGroupEntries = computed<WordGroupEntry[]>(() => {
  if (!isWordGroup.value || !content.value) return [];
  try {
    const parsed = JSON.parse(content.value) as { words?: WordGroupEntry[] };
    return Array.isArray(parsed.words) ? parsed.words : [];
  } catch {
    return [];
  }
});

/** 独立卡组 JSON 解析为可读卡片列表，仅用于只读上下文浏览。 */
const cardDeckEntries = computed<DeckCardEntry[]>(() => {
  if (!isCardDeck.value || !content.value) return [];
  const parsed = parseCardDeck(content.value);
  return parsed.ok ? parsed.document.cards : [];
});

/** 计算 Markdown 正文的高亮切分区间（基于 UTF-16 索引）。 */
const textSlices = computed<{ before: string; match: string; after: string }>(() => {
  const full = content.value;
  if (!full || isWordGroup.value || isCardDeck.value) return { before: full, match: "", after: "" };
  const source = props.source;
  if (source && source.from >= 0 && source.to > source.from && source.to <= full.length) {
    const slice = full.slice(source.from, source.to);
    if (!source.excerpt || slice === source.excerpt) {
      return { before: full.slice(0, source.from), match: slice, after: full.slice(source.to) };
    }
  }
  const probe = source?.excerpt?.trim() || props.sourceRef?.trim() || "";
  if (probe) {
    const idx = full.indexOf(probe);
    if (idx >= 0) {
      return { before: full.slice(0, idx), match: full.slice(idx, idx + probe.length), after: full.slice(idx + probe.length) };
    }
  }
  return { before: full, match: "", after: "" };
});

/** 抽屉打开或切换卡片所属笔记时按需加载正文，并滚动至高亮处。 */
async function load(): Promise<void> {
  if (!props.open || !props.notePath) return;
  if (loadedPath.value === props.notePath && content.value) {
    await scrollToHighlight();
    return;
  }
  loading.value = true;
  error.value = "";
  try {
    const file = await backend.readNote(props.notePath);
    content.value = file.content;
    loadedPath.value = props.notePath;
    await scrollToHighlight();
  } catch (err) {
    error.value = resolveError(err);
  } finally {
    loading.value = false;
  }
}

/** 将高亮的原文段落居中滚入视野。 */
async function scrollToHighlight(): Promise<void> {
  await nextTick();
  highlightEl.value?.scrollIntoView({ block: "center" });
}

watch(() => [props.open, props.notePath, props.cardId] as const, ([open]) => {
  if (open) void load();
}, { immediate: true });
</script>

<template>
  <aside
    v-if="open"
    class="flex w-[360px] max-w-[45vw] shrink-0 flex-col border-l border-hairline bg-bg-side/95"
    aria-label="原文上下文"
  >
    <header class="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-hairline px-3">
      <div class="flex min-w-0 items-center gap-1.5">
        <BookOpen :size="14" class="shrink-0 text-accent-strong" />
        <p class="truncate text-[12px] font-medium text-ink" :title="notePath">{{ title }}</p>
      </div>
      <button type="button" class="icon-btn !size-7" aria-label="关闭原文抽屉" @click="emit('close')">
        <X :size="14" />
      </button>
    </header>

    <div class="soft-scrollbar min-h-0 flex-1 overflow-y-auto px-4 py-3">
      <div v-if="loading" class="flex items-center justify-center gap-2 py-12 text-[12px] text-ink-3">
        <LoaderCircle :size="14" class="animate-spin text-accent-strong" />正在读取原文…
      </div>
      <p v-else-if="error" class="py-8 text-center text-[12px] text-danger">{{ error }}</p>

      <!-- 单词组只读预览 -->
      <div v-else-if="isWordGroup" class="space-y-2">
        <p class="text-[11px] text-ink-3">该卡片来自单词组文件，可在单词组编辑器中修改。</p>
        <div
          v-for="entry in wordGroupEntries"
          :key="entry.id || entry.word"
          :ref="(el) => { if (entry.id === cardId) highlightEl = el as HTMLElement | null; }"
          class="rounded-lg border p-2.5 text-[12px]"
          :class="entry.id === cardId ? 'border-accent bg-accent/10' : 'border-hairline bg-bg-paper'"
        >
          <p class="font-semibold text-ink">{{ entry.word }} <span v-if="entry.phonetic" class="font-mono text-[11px] font-normal text-ink-3">{{ entry.phonetic }}</span></p>
          <p v-if="entry.meaning" class="mt-1 text-ink-2">{{ entry.meaning }}</p>
          <p v-if="entry.example" class="mt-1 font-serif text-[11px] text-ink-3 italic">{{ entry.example }}</p>
        </div>
      </div>

      <!-- 独立卡组只读预览 -->
      <div v-else-if="isCardDeck" class="space-y-2">
        <p class="text-[11px] text-ink-3">该卡片来自独立卡组文件，可在卡组编辑器中修改。</p>
        <div
          v-for="entry in cardDeckEntries"
          :key="entry.id"
          :ref="(el) => { if (entry.id === cardId) highlightEl = el as HTMLElement | null; }"
          class="rounded-lg border p-2.5 text-[12px]"
          :class="entry.id === cardId ? 'border-accent bg-accent/10' : 'border-hairline bg-bg-paper'"
        >
          <p class="text-[10px] text-ink-3">{{ entry.kind === "cloze" ? "填空" : "问答" }}</p>
          <p class="mt-0.5 font-medium text-ink whitespace-pre-wrap">{{ entry.front }}</p>
          <p v-if="entry.back.trim()" class="mt-1 text-[11px] text-ink-2 whitespace-pre-wrap">{{ entry.back }}</p>
          <p v-if="entry.detail.trim()" class="mt-1 text-[10px] text-ink-3">{{ entry.detail }}</p>
        </div>
      </div>

      <!-- Markdown 原文只读预览 -->
      <div v-else class="font-serif text-[13px] leading-6 whitespace-pre-wrap text-ink-2 [overflow-wrap:anywhere]">
        <p v-if="sourceRef && !textSlices.match" class="mb-3 rounded-md bg-bg-paper px-2.5 py-1.5 font-sans text-[11px] text-ink-3">
          来源：{{ sourceRef }}
        </p>
        <span>{{ textSlices.before }}</span>
        <mark
          v-if="textSlices.match"
          ref="highlightEl"
          class="rounded bg-marker px-0.5 text-ink"
        >{{ textSlices.match }}</mark>
        <span>{{ textSlices.after }}</span>
      </div>
    </div>
  </aside>
</template>
