<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Brain, Keyboard, Plus, Trash2 } from "@lucide/vue";
import NoteTabs from "../NoteTabs.vue";
import NoteToolbar from "../NoteToolbar.vue";
import WordGroupList from "./WordGroupList.vue";
import WordPageForm from "./WordPageForm.vue";
import { documentTitleOf } from "../../domain/documentKind";
import {
  createEntry,
  parseWordGroup,
  serializeWordGroup,
  WORD_GROUP_FORMAT_VERSION,
  WORD_GROUP_MAX_PAGES,
  type WordEntry,
} from "../../domain/wordGroup";
import type { DictionaryEntry } from "../../domain/types";
import type { ConfirmRequest } from "../../composables/useConfirm";
import { notePersistence } from "../../services/stores/noteStore";

/**
 * 单词组分页编辑器：一页一个单词，编辑即序列化整份 JSON 交给保存服务。
 *
 * 契约：
 * - 标签行复用 NoteTabs + NoteToolbar，但永远不提供阅读模式（组不是 Markdown 正文）。
 * - 解析失败只读展示，绝不写盘；空组仍允许添加单词。
 * - 本组件是唯一序列化入口，保存服务只负责防抖写盘，后端负责卡片物化。
 * - 左右分栏：左侧列表固定显示，是唯一的翻页与「添加单词」入口（另有 Alt+←/→ 快捷键）。
 * - 右侧第一行是单词本身，只放本页的删除；打字背诵与复习本组在右侧卡片面板里，不在这里重复。
 */
const props = defineProps<{
  notePath: string;
  /** 磁盘内容（JSON 文本）；外部重载时覆盖本地状态，自己保存的回显会被忽略。 */
  content: string;
  panelOpen: boolean;
  readOnly?: boolean;
  suspended?: boolean;
  confirm?: (request: ConfirmRequest) => Promise<boolean>;
  tabs?: { path: string; title: string }[];
  tabsBusy?: boolean;
  /** 注入词典查询便于测试；缺省由页面表单走后端 ECDICT。 */
  lookupWord?: (word: string) => Promise<DictionaryEntry | null>;
}>();

const emit = defineEmits<{
  "select-tab": [path: string];
  "close-tab": [path: string];
  "toggle-panel": [];
  "save-content": [notePath: string, content: string];
  "start-review": [];
  "start-typing": [];
}>();

const pages = ref<WordEntry[]>([]);
const parseError = ref("");
const current = ref(0);
const form = ref<InstanceType<typeof WordPageForm> | null>(null);
/** 最近一次由本组件序列化并上抛的内容：用于区分"自己保存的回显"与"外部重载"。 */
let lastSerialized = "";
/** 是否存在尚未回显的本地改动：只影响右上角的保存状态文案。 */
const dirty = ref(false);

const title = computed(() => documentTitleOf(props.notePath));
const pageCount = computed(() => pages.value.length);
const hasReadyWords = computed(() => pages.value.some((item) => item.word.trim() && item.meaning.trim()));
const saveState = computed(() => notePersistence.states.get(props.notePath));
const savingIndicator = computed(() => dirty.value || saveState.value?.status === "dirty" || saveState.value?.status === "saving");
const currentEntry = computed<WordEntry | null>(() => pages.value[current.value] ?? null);
const readOnly = computed(() => Boolean(props.readOnly) || parseError.value.length > 0);
/** 能否新增页：只读与页数上限共同约束。 */
const canAdd = computed(() => !readOnly.value && pageCount.value < WORD_GROUP_MAX_PAGES);

/** 载入磁盘内容：只接受基本形状合法的文档，失败时清空并进入只读。 */
function load(content: string): void {
  const result = parseWordGroup(content);
  if (!result.ok) {
    pages.value = [];
    parseError.value = result.error;
    current.value = 0;
    return;
  }
  parseError.value = "";
  pages.value = result.document.words;
  if (current.value >= pages.value.length) {
    current.value = Math.max(0, pages.value.length - 1);
  }
}
load(props.content);

/** 外部重载（重扫、改名为当前路径等）覆盖本地状态；自己保存的回显不打断输入。 */
watch(() => props.content, (content) => {
  if (content === lastSerialized) {
    dirty.value = false;
    return;
  }
  load(content);
});

/** 切换到另一个单词组：重置序列化标记并从新内容载入，空组的相同 JSON 也不会被误判为回显。 */
watch(() => props.notePath, () => {
  current.value = 0;
  lastSerialized = "";
  dirty.value = false;
  load(props.content);
});

/** 序列化整份文档并上抛：内容未实际变化时跳过空保存，避免 dirty 卡在「保存中…」。 */
function touch(): void {
  if (readOnly.value) return;
  const serialized = serializeWordGroup({ formatVersion: WORD_GROUP_FORMAT_VERSION, words: pages.value });
  if (serialized === props.content) {
    lastSerialized = serialized;
    dirty.value = false;
    return;
  }
  lastSerialized = serialized;
  dirty.value = true;
  emit("save-content", props.notePath, lastSerialized);
}

/** 更新当前页字段：本地先改再序列化，翻页不会丢正在输入的内容。 */
function updateEntry(entry: WordEntry): void {
  if (readOnly.value) return;
  const index = current.value;
  if (!pages.value[index]) return;
  pages.value[index] = entry;
  touch();
}

/** 添加一页草稿并跳到新页，聚焦单词输入。 */
async function addPage(): Promise<void> {
  if (readOnly.value || pages.value.length >= WORD_GROUP_MAX_PAGES) return;
  pages.value = [...pages.value, createEntry()];
  current.value = pages.value.length - 1;
  touch();
  await focusWord();
}

/** 删除当前页：有内容的页先经确认，防止误触永久销毁该词复习历史。 */
async function deletePage(): Promise<void> {
  if (readOnly.value || pages.value.length === 0) return;
  const index = current.value;
  const entry = pages.value[index];
  if (entry && (entry.word.trim() || entry.meaning.trim()) && props.confirm) {
    const label = entry.word.trim() ? `「${entry.word.trim()}」` : "当前页";
    const confirmed = await props.confirm({
      title: `删除${label}？`,
      body: "该页及其复习历史会被一并删除，此操作不可恢复。",
      confirmLabel: "删除",
      danger: true,
    });
    if (!confirmed) return;
  }
  pages.value = pages.value.filter((_, at) => at !== index);
  current.value = Math.max(0, Math.min(index, pages.value.length - 1));
  touch();
  void focusWord();
}

/** 翻页：越界夹到首末页；内容已在编辑时保存，切换只移动焦点。 */
function goTo(index: number): void {
  const next = Math.max(0, Math.min(index, pages.value.length - 1));
  if (next === current.value) return;
  current.value = next;
  if (!readOnly.value) void focusWord();
}

/** 翻页后把焦点交给单词输入，方便连续录入。 */
async function focusWord(): Promise<void> {
  await nextTick();
  form.value?.focusWord();
}

/**
 * 翻页快捷键：Alt+←/→ 在输入框内也生效；Home/End 仅在焦点不在输入控件时生效。
 * 弹窗或覆盖层打开（suspended）时一律暂停，避免穿透翻页。
 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || event.isComposing || readOnly.value || pageCount.value === 0) return;
  if (event.altKey && !event.ctrlKey && !event.metaKey && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
    event.preventDefault();
    goTo(event.key === "ArrowLeft" ? current.value - 1 : current.value + 1);
    return;
  }
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
    || target instanceof HTMLSelectElement || target?.isContentEditable) return;
  if (event.key === "Home") {
    event.preventDefault();
    goTo(0);
    return;
  }
  if (event.key === "End") {
    event.preventDefault();
    goTo(pageCount.value - 1);
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
  // 打开或新建单词组后直接开始录入：焦点放到单词输入，不用先点一下。
  void focusWord();
});
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <div class="word-group-editor relative flex h-full min-h-0 flex-col overflow-hidden" :class="{ 'has-tabs': tabs?.length }">
    <NoteTabs v-if="tabs?.length" :tabs="tabs" :active-path="notePath" :busy="tabsBusy" @select="emit('select-tab', $event)" @close="emit('close-tab', $event)">
      <template #actions>
        <NoteToolbar inline :panel-open="panelOpen" :reading-enabled="false" @toggle-panel="emit('toggle-panel')" />
      </template>
    </NoteTabs>
    <NoteToolbar v-else :panel-open="panelOpen" :reading-enabled="false" @toggle-panel="emit('toggle-panel')" />

    <div class="flex min-h-0 flex-1">
      <aside class="flex w-56 shrink-0 flex-col border-r border-hairline">
        <div class="min-h-0 flex-1">
          <WordGroupList :pages="pages" :current="current" :can-add="canAdd" @select="goTo" @add="void addPage()" />
        </div>
        <div v-if="!readOnly" class="shrink-0 space-y-1.5 border-t border-hairline p-2.5">
          <button type="button" class="primary-btn w-full" :disabled="!hasReadyWords" @click="emit('start-review')">
            <Brain :size="13" />复习本组
          </button>
          <button type="button" class="ghost-btn w-full justify-center border border-hairline" :disabled="!hasReadyWords" @click="emit('start-typing')">
            <Keyboard :size="13" />打字背诵
          </button>
        </div>
      </aside>

      <div class="soft-scrollbar flex min-h-0 flex-1 flex-col overflow-y-auto px-8 py-6">
        <div class="flex min-h-0 w-full flex-1 flex-col">
          <p v-if="!tabs?.length" class="mb-3 shrink-0 truncate text-[13px] font-medium text-ink-2">{{ title }}</p>

          <p v-if="parseError" role="alert" class="mb-4 shrink-0 rounded-md border border-danger/40 bg-danger/5 px-3 py-2 text-[12px] text-danger">
            {{ parseError }}
          </p>

          <WordPageForm
            v-if="currentEntry"
            :key="currentEntry.id"
            ref="form"
            :entry="currentEntry"
            :read-only="readOnly"
            :lookup-word="lookupWord"
            @update:entry="updateEntry"
          >
            <template #actions>
              <span v-if="savingIndicator" class="text-[11px] text-ink-3" aria-live="polite">保存中…</span>
              <span v-else-if="saveState?.status === 'error'" class="text-[11px] text-danger" role="alert">保存失败</span>
              <button type="button" class="icon-btn" aria-label="删除本页" title="删除本页" :disabled="readOnly" @click="void deletePage()">
                <Trash2 :size="15" />
              </button>
            </template>
          </WordPageForm>

          <div v-else-if="!parseError" class="flex min-h-0 flex-1 flex-col items-center justify-center py-16 text-center">
            <p class="text-[13px] text-ink-2">还没有单词</p>
            <p class="mt-1 text-[11px] leading-5 text-ink-3">添加一页，填好单词与释义后会自动生成可复习的卡片。</p>
            <button type="button" class="primary-btn mt-4" :disabled="!canAdd" @click="void addPage()">
              <Plus :size="14" />添加单词
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
