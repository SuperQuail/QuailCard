<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { BookOpen, Braces, Brain, Plus, Trash2 } from "@lucide/vue";
import NoteTabs from "../NoteTabs.vue";
import NoteToolbar from "../NoteToolbar.vue";
import CardDeckList from "./CardDeckList.vue";
import { documentTitleOf } from "../../domain/documentKind";
import { parseClozeSegments, wrapSelectionAsCloze } from "../../domain/cloze";
import {
  CARD_DECK_FORMAT_VERSION,
  CARD_DECK_MAX_PAGES,
  createDeckEntry,
  parseCardDeck,
  serializeCardDeck,
  type DeckCardEntry,
  type DeckCardKind,
} from "../../domain/cardDeck";
import type { ConfirmRequest } from "../../composables/useConfirm";
import { notePersistence } from "../../services/stores/noteStore";

/**
 * 独立卡组分页编辑器（.qdeck）：支持问答卡与填空卡，无需依赖 Markdown 笔记。
 *
 * 契约：
 * - 解析失败进入只读展示，绝不写盘覆盖损坏或高版本文件。
 * - 序列化结果与磁盘内容一致时跳过保存，避免重复触发保存态卡滞。
 * - 保存后由后端同步物化 `.quailcard/decks/` 下的复习卡片，保留已有复习历史。
 */
const props = defineProps<{
  notePath: string;
  content: string;
  panelOpen: boolean;
  readOnly?: boolean;
  suspended?: boolean;
  confirm?: (request: ConfirmRequest) => Promise<boolean>;
  tabs?: { path: string; title: string }[];
  tabsBusy?: boolean;
}>();

const emit = defineEmits<{
  "select-tab": [path: string];
  "close-tab": [path: string];
  "toggle-panel": [];
  "save-content": [notePath: string, content: string];
  "start-review": [];
}>();

const pages = ref<DeckCardEntry[]>([]);
const parseError = ref("");
const current = ref(0);
const frontInput = ref<HTMLTextAreaElement | null>(null);
const rubricDraft = ref("");
let lastSerialized = "";
const dirty = ref(false);

const title = computed(() => documentTitleOf(props.notePath));
const pageCount = computed(() => pages.value.length);
const hasReadyCards = computed(() => pages.value.some((item) => item.front.trim().length > 0));
const saveState = computed(() => notePersistence.states.get(props.notePath));
const savingIndicator = computed(() => dirty.value || saveState.value?.status === "dirty" || saveState.value?.status === "saving");
const currentEntry = computed<DeckCardEntry | null>(() => pages.value[current.value] ?? null);
const readOnly = computed(() => Boolean(props.readOnly) || parseError.value.length > 0);
const canAdd = computed(() => !readOnly.value && pageCount.value < CARD_DECK_MAX_PAGES);

const clozeSegments = computed(() => (
  currentEntry.value?.kind === "cloze" ? parseClozeSegments(currentEntry.value.front) : []
));
const clozeBlankCount = computed(() => clozeSegments.value.filter((seg) => seg.kind === "blank").length);
/** 填空预览提示文案（避免模板双花括号被解析为插值结束符）。 */
const clozeStatusHint = computed(() => (
  clozeBlankCount.value > 0
    ? `已识别 ${clozeBlankCount.value} 处填空`
    : "需至少 1 处 {{关键词}} 才会生成复习卡"
));

/** 载入磁盘 JSON 内容，版本熔断或损坏时只读报错。 */
function load(content: string): void {
  const result = parseCardDeck(content);
  if (!result.ok) {
    pages.value = [];
    parseError.value = result.error;
    current.value = 0;
    return;
  }
  parseError.value = "";
  pages.value = result.document.cards;
  if (current.value >= pages.value.length) {
    current.value = Math.max(0, pages.value.length - 1);
  }
  syncRubricDraft();
}

/** 翻页或载入后同步采分点编辑文本。 */
function syncRubricDraft(): void {
  rubricDraft.value = currentEntry.value?.rubric.join("\n") ?? "";
}

load(props.content);

watch(() => props.content, (content) => {
  if (content === lastSerialized) {
    dirty.value = false;
    return;
  }
  load(content);
});

watch(() => props.notePath, () => {
  current.value = 0;
  lastSerialized = "";
  dirty.value = false;
  load(props.content);
});

watch(current, () => syncRubricDraft());

/** 序列化整份卡组并上抛保存；内容无变化时跳过写盘。 */
function touch(): void {
  if (readOnly.value) return;
  const serialized = serializeCardDeck({ formatVersion: CARD_DECK_FORMAT_VERSION, cards: pages.value });
  if (serialized === props.content) {
    lastSerialized = serialized;
    dirty.value = false;
    return;
  }
  lastSerialized = serialized;
  dirty.value = true;
  emit("save-content", props.notePath, lastSerialized);
}

/** 更新当前卡片页字段并触发防抖保存。 */
function patchCurrent(patch: Partial<DeckCardEntry>): void {
  if (readOnly.value) return;
  const index = current.value;
  const target = pages.value[index];
  if (!target) return;
  pages.value[index] = { ...target, ...patch };
  touch();
}

/** 更新采分点文本（按顿号/逗号/换行拆分为数组）。 */
function onRubricInput(raw: string): void {
  rubricDraft.value = raw;
  const points = raw.split(/[、,，\n]/).map((item) => item.trim()).filter(Boolean);
  patchCurrent({ rubric: points });
}

/** 选中题干片段一键生成填空标记并恢复光标。 */
async function wrapSelectedCloze(): Promise<void> {
  const entry = currentEntry.value;
  if (!entry || readOnly.value) return;
  const el = frontInput.value;
  const from = el?.selectionStart ?? entry.front.length;
  const to = el?.selectionEnd ?? entry.front.length;
  const wrapped = wrapSelectionAsCloze(entry.front, from, to);
  patchCurrent({ front: wrapped.text });
  await nextTick();
  el?.focus();
  el?.setSelectionRange(wrapped.selectionStart, wrapped.selectionEnd);
}

/** 新增一页指定卡型的空白卡片并聚焦题干输入。 */
async function addPage(kind: DeckCardKind = "qa"): Promise<void> {
  if (!canAdd.value) return;
  pages.value = [...pages.value, createDeckEntry(kind)];
  current.value = pages.value.length - 1;
  syncRubricDraft();
  touch();
  await focusFront();
}

/** 删除当前卡片页：有内容时先确认，避免误触销毁复习历史。 */
async function deletePage(): Promise<void> {
  if (readOnly.value || pages.value.length === 0) return;
  const index = current.value;
  const entry = pages.value[index];
  if (entry && (entry.front.trim() || entry.back.trim()) && props.confirm) {
    const confirmed = await props.confirm({
      title: "删除这张卡片？",
      body: "该卡片及其复习记录会被一并删除，此操作不可恢复。",
      confirmLabel: "删除",
      danger: true,
    });
    if (!confirmed) return;
  }
  pages.value = pages.value.filter((_, at) => at !== index);
  current.value = Math.max(0, Math.min(index, pages.value.length - 1));
  syncRubricDraft();
  touch();
  void focusFront();
}

/** 切换到指定卡片页。 */
function goTo(index: number): void {
  const next = Math.max(0, Math.min(index, pages.value.length - 1));
  if (next === current.value) return;
  current.value = next;
  if (!readOnly.value) void focusFront();
}

/** 聚焦当前页题干输入框。 */
async function focusFront(): Promise<void> {
  await nextTick();
  frontInput.value?.focus();
}

/** 翻页快捷键：Alt+←/→ 输入态亦可用；Home/End 仅非输入态生效；弹窗打开时暂停。 */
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
  void focusFront();
});
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <div class="card-deck-editor relative flex h-full min-h-0 flex-col overflow-hidden" :class="{ 'has-tabs': tabs?.length }">
    <NoteTabs v-if="tabs?.length" :tabs="tabs" :active-path="notePath" :busy="tabsBusy" @select="emit('select-tab', $event)" @close="emit('close-tab', $event)">
      <template #actions>
        <NoteToolbar inline :panel-open="panelOpen" :reading-enabled="false" @toggle-panel="emit('toggle-panel')" />
      </template>
    </NoteTabs>
    <NoteToolbar v-else :panel-open="panelOpen" :reading-enabled="false" @toggle-panel="emit('toggle-panel')" />

    <div class="flex min-h-0 flex-1">
      <aside class="flex w-56 shrink-0 flex-col border-r border-hairline">
        <div class="min-h-0 flex-1">
          <CardDeckList :pages="pages" :current="current" :can-add="canAdd" @select="goTo" @add="(kind) => void addPage(kind)" />
        </div>
        <div v-if="!readOnly" class="shrink-0 border-t border-hairline p-2.5">
          <button type="button" class="primary-btn w-full" :disabled="!hasReadyCards" @click="emit('start-review')">
            <Brain :size="13" />复习本卡组
          </button>
        </div>
      </aside>

      <div class="soft-scrollbar flex min-h-0 flex-1 flex-col overflow-y-auto px-8 py-6">
        <div class="mx-auto flex min-h-0 w-full max-w-[760px] flex-1 flex-col">
          <p v-if="!tabs?.length" class="mb-3 shrink-0 truncate text-[13px] font-medium text-ink-2">{{ title }}</p>

          <p v-if="parseError" role="alert" class="mb-4 shrink-0 rounded-md border border-danger/40 bg-danger/5 px-3 py-2 text-[12px] text-danger">
            {{ parseError }}
          </p>

          <div v-if="currentEntry" :key="currentEntry.id" class="flex min-h-0 flex-1 flex-col gap-4">
            <div class="flex items-center justify-between gap-2 border-b border-hairline pb-3">
              <div class="inline-flex rounded-lg bg-bg-side p-0.5 text-[11px]" role="group" aria-label="卡片类型">
                <button
                  type="button"
                  class="flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition"
                  :class="currentEntry.kind === 'qa' ? 'bg-bg-paper text-accent-strong shadow-xs' : 'text-ink-3 hover:text-ink-2'"
                  :disabled="readOnly"
                  @click="patchCurrent({ kind: 'qa' })"
                >
                  <BookOpen :size="12" />问答卡
                </button>
                <button
                  type="button"
                  class="flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition"
                  :class="currentEntry.kind === 'cloze' ? 'bg-bg-paper text-accent-strong shadow-xs' : 'text-ink-3 hover:text-ink-2'"
                  :disabled="readOnly"
                  @click="patchCurrent({ kind: 'cloze' })"
                >
                  <Braces :size="12" />填空卡
                </button>
              </div>

              <div class="flex items-center gap-2">
                <span v-if="savingIndicator" class="text-[11px] text-ink-3" aria-live="polite">保存中…</span>
                <span v-else-if="saveState?.status === 'error'" class="text-[11px] text-danger" role="alert">保存失败</span>
                <button type="button" class="icon-btn" aria-label="删除本卡" title="删除本卡" :disabled="readOnly" @click="void deletePage()">
                  <Trash2 :size="15" />
                </button>
              </div>
            </div>

            <label class="block">
              <span class="mb-1.5 flex items-center justify-between gap-2 text-[11px] font-medium text-ink-2">
                <span>{{ currentEntry.kind === "cloze" ? "填空题干" : "问题" }}</span>
                <button
                  v-if="currentEntry.kind === 'cloze'"
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-hairline bg-bg-side px-2 py-0.5 text-[10px] font-medium text-accent-strong transition hover:border-accent"
                  :disabled="readOnly"
                  @mousedown.prevent
                  @click="void wrapSelectedCloze()"
                >
                  <Braces :size="11" />设为填空
                </button>
              </span>
              <textarea
                ref="frontInput"
                :value="currentEntry.front"
                :disabled="readOnly"
                :rows="currentEntry.kind === 'cloze' ? 4 : 3"
                class="field-textarea font-sans text-[13px] leading-6"
                :placeholder="currentEntry.kind === 'cloze' ? '输入带填空的句子，如：HTTP/2 通过 {{c1::多路复用}} 解决队头阻塞' : '输入面试题、考点或概念提问'"
                @input="patchCurrent({ front: ($event.target as HTMLTextAreaElement).value })"
              />
            </label>

            <div v-if="currentEntry.kind === 'cloze'" class="rounded-lg border border-hairline bg-bg-side/60 px-3.5 py-2.5 text-[12px]">
              <div class="mb-1 flex items-center justify-between text-[10px] text-ink-3">
                <span>填空预览</span>
                <span :class="clozeBlankCount > 0 ? 'text-accent-strong' : 'text-warning'">
                  {{ clozeStatusHint }}
                </span>
              </div>
              <p v-if="currentEntry.front.trim()" class="leading-6 whitespace-pre-wrap text-ink-2">
                <template v-for="(seg, idx) in clozeSegments" :key="seg.kind === 'blank' ? seg.id : `p-${idx}`">
                  <span v-if="seg.kind === 'text'">{{ seg.text }}</span>
                  <span v-else class="mx-0.5 rounded bg-accent/15 px-1.5 py-0.5 font-medium text-accent-strong">{{ seg.answer }}<span v-if="seg.hint" class="ml-1 text-[10px] text-ink-3">({{ seg.hint }})</span></span>
                </template>
              </p>
              <p v-else class="text-[11px] text-ink-3">输入文本后选中关键词点击「设为填空」即可生成填空。</p>
            </div>

            <label class="block">
              <span class="mb-1.5 block text-[11px] font-medium text-ink-2">
                {{ currentEntry.kind === "cloze" ? "补充解析（可选）" : "参考答案" }}
              </span>
              <textarea
                :value="currentEntry.back"
                :disabled="readOnly"
                :rows="currentEntry.kind === 'cloze' ? 3 : 6"
                class="field-textarea font-sans text-[13px] leading-6"
                :placeholder="currentEntry.kind === 'cloze' ? '可选：全部揭晓后显示的原理解释或延伸对比' : '输入标准参考答案'"
                @input="patchCurrent({ back: ($event.target as HTMLTextAreaElement).value })"
              />
            </label>

            <label v-if="currentEntry.kind === 'qa'" class="block">
              <span class="mb-1.5 block text-[11px] font-medium text-ink-2">采分点（可选）</span>
              <textarea
                :value="rubricDraft"
                :disabled="readOnly"
                rows="3"
                class="field-textarea text-[12px] leading-5"
                placeholder="换行或顿号分隔，例如：&#10;说明底层数据结构&#10;对比时间复杂度与适用场景"
                @input="onRubricInput(($event.target as HTMLTextAreaElement).value)"
              />
            </label>

            <label class="block">
              <span class="mb-1.5 block text-[11px] font-medium text-ink-2">备注 / 出处（可选）</span>
              <input
                :value="currentEntry.detail"
                :disabled="readOnly"
                class="field-input text-[12px]"
                placeholder="例如：操作系统高频题 · 进程调度"
                @input="patchCurrent({ detail: ($event.target as HTMLInputElement).value })"
              />
            </label>
          </div>

          <div v-else-if="!parseError" class="flex min-h-0 flex-1 flex-col items-center justify-center py-16 text-center">
            <p class="text-[13px] text-ink-2">还没有卡片</p>
            <p class="mt-1 text-[11px] leading-5 text-ink-3">独立卡组不依赖 Markdown 笔记，适合直接整理面试题库或考前填空。</p>
            <div class="mt-4 flex gap-2">
              <button type="button" class="primary-btn" :disabled="!canAdd" @click="void addPage('qa')">
                <Plus :size="14" />添加问答卡
              </button>
              <button type="button" class="ghost-btn border border-hairline" :disabled="!canAdd" @click="void addPage('cloze')">
                <Plus :size="14" />添加填空卡
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
