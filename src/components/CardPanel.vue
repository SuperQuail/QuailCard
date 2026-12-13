<script setup lang="ts">
import type { ConfirmRequest } from "../composables/useConfirm";
import { useCardMaintenance } from "../composables/useCardMaintenance";
import { Archive, BookOpen, Braces, Brain, Keyboard, Pause, Pencil, Play, Plus, Sparkles, Trash2, Type } from "@lucide/vue";
import { computed, type Component } from "vue";
import type { NoteCard } from "../domain/types";

/**
 * 卡片列表：只负责"当前文档有哪些卡片"的展示与操作上抛。
 * 大纲与反链已拆到右栏同级页签（NoteSidePanel），这里不再兼任第二职责。
 */
const props = withDefaults(defineProps<{
  cards: NoteCard[];
  confirm?: (request: ConfirmRequest) => Promise<boolean>;
  activeCardId: string | null;
  /** 单词组卡片区：只读展示，隐藏 AI 拆卡 / 手动添加 / 编辑 / 删除，保留「复习本组」与打字背诵。 */
  wordGroup?: boolean;
  /** 独立卡组卡片区：只读展示，隐藏 AI 拆卡 / 手动添加 / 编辑 / 删除，保留「复习本卡组」。 */
  cardDeck?: boolean;
}>(), { wordGroup: false, cardDeck: false });

const emit = defineEmits<{
  "edit-card": [cardId: string];
  "add-card": [];
  "open-ai-split": [];
  "start-review": [];
  "start-typing": [];
}>();

/** 独立组（单词组 / 独立卡组）由左侧编辑器统一维护，卡片区只读派生。 */
const isStandalone = computed(() => props.wordGroup || props.cardDeck);
const { view, hidden, busy, loading, saving, error, message, undoId, select, apply, refresh } = useCardMaintenance(props);
const views = { current: "当前", archived: "归档", trashed: "回收站" } as const;
const current = computed(() => isStandalone.value || view.value === "current");
const visibleCards = computed(() => current.value ? props.cards : hidden.value);
/** 卡组和笔记都跳过暂停项，缺少状态的旧快照仍可复习。 */
const studyCards = computed(() => props.cards.filter((card) => !card.status || card.status === "active"));
const hasVocabulary = computed(() => studyCards.value.some((card) => card.kind === "vocabulary"));

/** 卡型展示元数据映射表，新增卡型只增表项。 */
const KIND_META: Record<string, { label: string; icon: Component }> = {
  vocabulary: { label: "单词", icon: Type },
  cloze: { label: "填空", icon: Braces },
  qa: { label: "问答", icon: BookOpen },
};

/** 返回卡片类型的展示标签。 */
function kindLabel(kind: string): string {
  return KIND_META[kind]?.label ?? "问答";
}

/** 返回卡片类型的图标组件。 */
function kindIcon(kind: string): Component {
  return KIND_META[kind]?.icon ?? BookOpen;
}
</script>

<template>
  <div class="relative flex h-full flex-col">
    <div v-if="!isStandalone" class="px-3 pt-2 text-[11px] text-ink-3">
      <div class="flex items-center gap-1">
        <button v-for="(label, key) in views" :key="key" type="button" :aria-pressed="view === key"
          class="rounded-md px-2 py-1 hover:text-ink" :class="{ 'bg-bg-paper font-medium text-ink': view === key }"
          :disabled="saving" @click="select(key)">{{ label }}</button>
      </div>
      <div v-if="message" role="status" class="mt-1 flex items-center justify-between px-2">
        {{ message }}
        <button v-if="undoId" type="button" class="text-accent-strong" :disabled="busy" @click="apply('undo')">撤销</button>
      </div>
      <p v-if="error" role="alert" class="mt-1 break-words text-danger">{{ error }}
        <button type="button" class="underline" :disabled="busy" @click="refresh">刷新</button>
      </p>
    </div>
    <div :key="view" class="soft-scrollbar min-h-0 flex-1 overflow-y-auto px-3 py-2">
      <p v-if="loading" class="py-10 text-center text-xs text-ink-3">正在加载…</p>
      <p v-else-if="!current && !visibleCards.length" class="py-10 text-center text-xs text-ink-3">
        {{ error ? '' : view === 'trashed' ? '回收站为空' : '暂无归档卡片' }}
      </p>
      <div v-else-if="visibleCards.length === 0" class="flex flex-col items-center px-4 py-10 text-center">
        <Sparkles :size="20" class="text-ink-3" />
        <p class="mt-3 text-[12px] font-medium">{{ wordGroup ? "还没有单词" : "还没有卡片" }}</p>
        <p v-if="wordGroup" class="mt-1 text-[11px] leading-5 text-ink-3">在编辑区分页填写单词与释义后自动生成卡片。</p>
        <p v-else-if="cardDeck" class="mt-1 text-[11px] leading-5 text-ink-3">在编辑区分页填写问答或填空卡片后自动生成可复习卡片。</p>
        <button v-else type="button" class="primary-btn mt-4" @click="emit('open-ai-split')">
          <Sparkles :size="14" />AI 拆卡
        </button>
      </div>

      <ul v-else class="space-y-1.5">
        <li
          v-for="card in visibleCards"
          :key="card.id"
          class="rounded-lg border transition"
          :class="activeCardId === card.id ? 'border-accent/60 bg-bg-active/50' : 'border-hairline bg-bg-paper hover:border-accent/40'"
        >
          <div class="px-3 pt-2.5 pb-2">
            <p class="break-words text-[12px] leading-5 font-medium" :class="current ? 'line-clamp-2' : 'whitespace-pre-wrap'">{{ card.front }}</p>
            <p v-if="card.back.trim()" class="mt-1 break-words text-[11px] leading-4 text-ink-3" :class="current ? 'line-clamp-2' : 'whitespace-pre-wrap'">{{ card.back }}</p>
            <p v-if="!current" class="whitespace-pre-wrap break-words text-[11px] text-ink-3">{{ [card.detail, card.example, ...card.rubricPoints].filter(Boolean).join('\n') }}</p>
            <div class="mt-2 flex items-center justify-between">
              <span class="flex items-center gap-1 text-[10px] text-ink-3">
                <component :is="kindIcon(card.kind)" :size="11" />{{ kindLabel(card.kind) }}
                <span v-if="card.status === 'suspended'">已暂停</span>
                <span v-else-if="current && card.schedulerPhase !== 'review' && card.intervalDays === 0" class="ml-1 rounded-full bg-marker px-1.5 py-px font-semibold text-accent-strong">今日</span>
              </span>
              <fieldset v-if="!isStandalone" :disabled="busy" class="flex items-center gap-0.5">
                <template v-if="current">
                  <button type="button" class="icon-btn !size-6" title="编辑卡片" @click="emit('edit-card', card.id)"><Pencil :size="12" /></button>
                  <button v-if="card.status === 'suspended'" type="button" class="icon-btn !size-6" title="恢复复习" @click="apply('active', card)"><Play :size="12" /></button>
                  <button v-else type="button" class="icon-btn !size-6" title="暂停复习" @click="apply('suspended', card)"><Pause :size="12" /></button>
                  <button type="button" class="icon-btn !size-6" title="归档卡片" @click="apply('archived', card)"><Archive :size="12" /></button>
                </template>
                <button v-else type="button" class="ghost-btn" @click="apply(view === 'trashed' ? 'restore' : 'active', card)">恢复</button>
                <button v-if="view === 'trashed'" type="button" class="ghost-btn hover:!text-danger" @click="apply('permanent', card)">永久删除</button>
                <button v-else type="button" class="icon-btn !size-6 hover:!text-danger" title="移至回收站" @click="apply('trash', card)"><Trash2 :size="12" /></button>
              </fieldset>
            </div>
          </div>
        </li>
      </ul>
    </div>

    <footer v-if="current" class="space-y-1.5 border-t border-hairline p-3">
      <button type="button" class="primary-btn w-full" :disabled="!studyCards.length || busy" @click="emit('start-review')">
        <Brain :size="14" />{{ wordGroup ? "复习本组" : cardDeck ? "复习本卡组" : "复习这篇笔记" }}
      </button>
      <button v-if="!cardDeck" type="button" class="ghost-btn w-full justify-center border border-hairline" :disabled="!hasVocabulary || busy" @click="emit('start-typing')">
        <Keyboard :size="13" />打字背诵单词
      </button>
      <div v-if="!isStandalone" class="grid grid-cols-2 gap-1.5">
        <button type="button" class="ghost-btn justify-center border border-hairline" @click="emit('open-ai-split')">
          <Sparkles :size="13" />AI 拆卡
        </button>
        <button type="button" class="ghost-btn justify-center border border-hairline" @click="emit('add-card')">
          <Plus :size="13" />手动添加
        </button>
      </div>
    </footer>
  </div>
</template>
