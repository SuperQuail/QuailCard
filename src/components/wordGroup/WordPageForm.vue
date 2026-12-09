<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import { BookOpenCheck, Search, Sparkles } from "@lucide/vue";
import { extractDictionaryBadges, formatDictionaryMeaning, parseExchange } from "../../domain/dictionaryMeta";
import { normalizePhonetic, WORD_ENTRY_LIMITS, type WordEntry } from "../../domain/wordGroup";
import type { DictionaryEntry } from "../../domain/types";
import { usePhoneticLookup } from "../../composables/usePhoneticLookup";

/**
 * 单词组单页表单：单词 / 音标 / 释义 / 例句 + ECDICT 词典智能参考与一键填释义。
 *
 * 契约：组件不持有页面状态，每次编辑上抛完整页面对象，由编辑器统一序列化保存；
 * 自动查询只在音标为空时自动填入音标，绝不覆盖手填内容；释义通过显式按钮一键填入，
 * 并展示柯林斯星级、牛津 3000、词频与词形变化等 ECDICT 丰富元数据。
 */
const props = defineProps<{
  entry: WordEntry;
  readOnly?: boolean;
  /** 注入词典查询便于测试；缺省由组合函数走后端 ECDICT。 */
  lookupWord?: (word: string) => Promise<DictionaryEntry | null>;
}>();

const emit = defineEmits<{ "update:entry": [entry: WordEntry] }>();

const wordInput = ref<HTMLInputElement | null>(null);
/** 中文输入法组合期间不触发查询；确认候选后由 compositionend 补一次。 */
let composing = false;
/** 只有显式点击「查询音标」才允许覆盖手填音标。 */
let forceFill = false;
/** 标记用户是否在本页编辑过单词：防止浏览已有单词并点击左侧列表切页时，blur 触发多余查词导致参考条闪现。 */
let wordEdited = false;

const lookup = usePhoneticLookup({
  lookup: props.lookupWord,
  onResult: (result) => {
    const override = forceFill;
    forceFill = false;
    const phonetic = normalizePhonetic(result?.phonetic ?? "");
    if (!phonetic || phonetic === props.entry.phonetic) return;
    // 自动查询只填空音标；显式按钮才会覆盖用户手填的值。
    if (!override && props.entry.phonetic.trim()) return;
    emit("update:entry", { ...props.entry, phonetic });
  },
});
const { status: lookupStatus, entry: dictEntry } = lookup;

const dictMeaning = computed(() => formatDictionaryMeaning(dictEntry.value?.translation));
const dictBadges = computed(() => extractDictionaryBadges(dictEntry.value));
const dictExchanges = computed(() => parseExchange(dictEntry.value?.exchange));
/** 词典查到释义或元数据时展示轻量的 ECDICT 参考条。 */
const hasDictReference = computed(() => (
  Boolean(dictEntry.value) && (Boolean(dictMeaning.value) || dictBadges.value.length > 0 || dictExchanges.value.length > 0)
));

/** 查询状态文案：失败与未收录都明确告知可手填，不弹错误。 */
const lookupHint = computed(() => {
  if (lookupStatus.value === "loading") return "查询中…";
  if (lookupStatus.value === "ready") return "已查到词典";
  if (lookupStatus.value === "missing") return dictEntry.value ? "已查到词典（无音标）" : "词典未收录，可手填";
  if (lookupStatus.value === "error") return "查询失败，可手填";
  return "";
});

/** 一键将 ECDICT 词典释义填入本页释义字段（不超出长度上限）。 */
function applyDictMeaning(): void {
  if (props.readOnly || !dictMeaning.value) return;
  const clamped = dictMeaning.value.slice(0, WORD_ENTRY_LIMITS.meaning);
  if (clamped === props.entry.meaning) return;
  emit("update:entry", { ...props.entry, meaning: clamped });
}

/** 整页上抛：保持对象形状固定，编辑器据此立即序列化。 */
function patch(field: keyof WordEntry, event: Event): void {
  const value = (event.target as HTMLInputElement | HTMLTextAreaElement).value;
  emit("update:entry", { ...props.entry, [field]: value });
}

/** 释义与例句：直接上抛内容，高度由布局撑满，不再按内容逐次调整。 */
function inputText(field: "meaning" | "example", event: Event): void {
  patch(field, event);
}

/** 单词输入：先发布内容，再按组合输入状态安排防抖查询。 */
function inputWord(event: Event): void {
  wordEdited = true;
  const value = (event.target as HTMLInputElement).value;
  emit("update:entry", { ...props.entry, word: value });
  lookup.input(value, composing || (event as InputEvent).isComposing);
}

/** 组合输入开始：只暂停查询，不阻塞文本输入。 */
function compositionStart(): void {
  composing = true;
}

/** 组合输入结束：用最终文本补一次查询安排。 */
function compositionEnd(event: CompositionEvent): void {
  composing = false;
  lookup.input((event.target as HTMLInputElement).value, false);
}

/** 回车或按钮：跳过防抖立即查询，并允许覆盖手填音标。 */
function queryPhonetic(): void {
  if (props.readOnly || !props.entry.word.trim()) return;
  forceFill = true;
  void lookup.lookupNow(props.entry.word);
}

/** 失焦补查：仅在本页编辑过新词且音标仍空时补一次，避免切页失焦触发闪烁查询。 */
function onWordBlur(): void {
  if (props.readOnly || !wordEdited) return;
  const word = props.entry.word.trim();
  if (!word || props.entry.phonetic.trim()) return;
  if (lookupStatus.value === "loading" || lookupStatus.value === "ready") return;
  void lookup.lookupNow(word);
}

/** 翻页后聚焦单词输入；已有词时不强制全选，避免浏览词表时误敲覆盖整词。 */
function focusWord(): void {
  const input = wordInput.value;
  if (!input) return;
  input.focus();
  const len = input.value.length;
  input.setSelectionRange?.(len, len);
}

defineExpose({ focusWord });
onBeforeUnmount(() => lookup.dispose());
</script>

<template>
  <div class="word-page-form flex min-h-0 flex-1 flex-col gap-4">
    <!-- 第一行就是单词：大字无框，音标紧随其后，本页的删除与保存状态由编辑器放进 actions 插槽。 -->
    <div class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1">
      <input
        ref="wordInput"
        :value="entry.word"
        :maxlength="WORD_ENTRY_LIMITS.word"
        :readonly="readOnly"
        class="min-w-0 flex-1 border-0 border-b border-transparent bg-transparent pb-1 !text-[26px] leading-tight font-semibold text-ink placeholder:font-normal placeholder:text-ink-3/60 focus:border-accent focus-visible:!outline-none"
        placeholder="输入单词"
        aria-label="单词"
        autocomplete="off"
        spellcheck="false"
        @input="inputWord"
        @compositionstart="compositionStart"
        @compositionend="compositionEnd"
        @keydown.enter.prevent="queryPhonetic"
        @blur="onWordBlur"
      />
      <input
        :value="entry.phonetic"
        :maxlength="WORD_ENTRY_LIMITS.phonetic"
        :readonly="readOnly"
        class="w-44 shrink-0 rounded border border-transparent bg-transparent px-1 py-0.5 !text-[13px] text-ink-2 placeholder:!text-[12px] placeholder:text-ink-3/60 hover:border-hairline focus:border-hairline focus-visible:!outline-none"
        placeholder="音标"
        aria-label="音标"
        autocomplete="off"
        @input="patch('phonetic', $event)"
      />
      <button
        type="button"
        class="icon-btn shrink-0"
        aria-label="查询音标"
        title="查询 ECDICT 词典（单词框内回车同效）"
        :disabled="readOnly || !entry.word.trim() || lookupStatus === 'loading'"
        @click="queryPhonetic"
      >
        <Search :size="15" />
      </button>
      <span class="shrink-0 text-[11px] text-ink-3" aria-live="polite">{{ lookupHint }}</span>
      <div class="ml-auto flex shrink-0 items-center gap-1.5">
        <slot name="actions" />
      </div>
    </div>

    <!-- ECDICT 智能参考条：星级/牛津核心/词频、词形变化与一键填入释义 -->
    <div
      v-if="hasDictReference"
      class="shrink-0 rounded-lg border border-hairline bg-bg-side/70 px-3.5 py-2.5 text-[12px]"
      aria-label="ECDICT 词典参考"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <span class="inline-flex items-center gap-1 text-[11px] font-medium text-ink-2">
            <BookOpenCheck :size="13" class="text-accent-strong" />词典参考
          </span>
          <span
            v-for="badge in dictBadges"
            :key="badge"
            class="rounded-full bg-bg-paper px-2 py-0.5 text-[10px] font-medium text-ink-2 ring-1 ring-hairline"
          >{{ badge }}</span>
        </div>
        <button
          v-if="dictMeaning && !readOnly"
          type="button"
          class="ghost-btn !h-6 !px-2 text-[11px] text-accent-strong"
          @click="applyDictMeaning"
        >
          <Sparkles :size="12" />{{ entry.meaning.trim() ? "替换为词典释义" : "填入词典释义" }}
        </button>
      </div>
      <p v-if="dictMeaning" class="mt-1.5 whitespace-pre-wrap text-[12px] leading-5 text-ink-2">{{ dictMeaning }}</p>
      <p v-if="dictExchanges.length > 0" class="mt-1.5 text-[11px] leading-5 text-ink-3">
        {{ dictExchanges.map((item) => `${item.label} ${item.value}`).join(" · ") }}
      </p>
    </div>

    <!-- 宽窗口下释义与例句并排，避免右侧留出大片空白；窄窗口自动退回上下排列。 -->
    <div class="grid min-h-0 flex-1 gap-4 md:grid-cols-2">
      <label class="flex min-h-0 flex-col">
        <span class="mb-1.5 block text-[11px] text-ink-3">释义</span>
        <textarea
          :value="entry.meaning"
          :maxlength="WORD_ENTRY_LIMITS.meaning"
          :readonly="readOnly"
          class="field-input min-h-[64px] w-full flex-1 resize-none py-2 leading-6"
          placeholder="例如 短暂的；转瞬即逝的"
          aria-label="释义"
          @input="inputText('meaning', $event)"
        />
      </label>

      <label class="flex min-h-0 flex-col">
        <span class="mb-1.5 block text-[11px] text-ink-3">例句<span class="ml-1.5 text-[10px] text-ink-3/70">可选</span></span>
        <textarea
          :value="entry.example"
          :maxlength="WORD_ENTRY_LIMITS.example"
          :readonly="readOnly"
          class="field-input min-h-[64px] w-full flex-1 resize-none py-2 leading-6"
          placeholder="例如 Fame in the digital age can be remarkably ephemeral."
          aria-label="例句"
          @input="inputText('example', $event)"
        />
      </label>
    </div>
  </div>
</template>
