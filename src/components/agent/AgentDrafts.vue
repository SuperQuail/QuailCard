<script setup lang="ts">
import { computed, ref } from "vue";
import type { AgentMessage } from "../../domain/agent";
import type { DraftSelection } from "./useAgentDraftSelection";
import type { GeneratedCard, GenerationPreview } from "../../domain/generation";
import { isPhonetic } from "../../domain/phonetic";
import PhoneticAudio from "./PhoneticAudio.vue";
import VirtualScrollbar from "../VirtualScrollbar.vue";

/** 草稿列表滚动容器与浮层滚动条同级。 */
const draftsScroll = ref<HTMLElement | null>(null);
const props = defineProps<{ message: AgentMessage; disabled: boolean; selection?: DraftSelection; active: boolean }>();
const emit = defineEmits<{ choose: [messageId: string, ids: string[]] }>();
const cards = computed(() => (props.message.data?.cards ?? []) as GeneratedCard[]);
const preview = computed(() => props.message.data?.preview as GenerationPreview | undefined);
const request = computed(() => preview.value?.request);
const adopted = computed(() => (props.message.data?.adoptedIds ?? []) as string[]);
const warnings = computed(() => (props.message.data?.warnings ?? []) as string[]);
const available = computed(() => props.selection?.available ?? []);
// 勾选只改变确认栏的目标与数量，最终写入由用户在输入框上方确认。
const selected = computed({
  get: () => props.selection?.selected ?? [],
  set: (ids: string[]) => emit("choose", props.message.id, ids),
});
const modes = { append: "追加", supplement: "补充", regenerate: "重新生成" };
const kinds: Record<string, string> = { qa: "问答", cloze: "填空", vocabulary: "单词" };
const labels: Record<string, string> = { front: "正面", back: "背面", detail: "说明", example: "例句", aliases: "可接受答案", rubric: "采分点", source: "来源" };
const extras = ["example", "aliases", "rubric", "source"];

/** 旧会话只在批次上保存类型，仍可按原有身份采纳。 */
function kindLabel(card: GeneratedCard): string {
  return kinds[card.kind ?? String(props.message.data?.kind)] ?? "卡片";
}
</script>
<template>
  <section class="rounded-xl border border-hairline bg-bg-side p-4" aria-label="Agent 生成的卡片草稿">
    <div class="flex flex-wrap items-center justify-between gap-1">
      <p class="min-w-0 break-all text-[13px] font-medium">{{ cards.length }} 张卡片草稿 · {{ message.data?.path }}</p>
      <div v-if="available.length" class="flex items-center gap-1">
        <button v-if="!active" type="button" class="ghost-btn" :disabled="disabled" @click="emit('choose', message.id, selected)">选择采纳</button>
        <button v-else type="button" class="ghost-btn" :disabled="disabled" @click="selected = selected.length === available.length ? [] : available">
          {{ selected.length === available.length ? '取消全选' : '全选' }}
        </button>
      </div>
    </div>
    <p v-if="request" class="mt-1 text-[12px] text-ink-2">
      {{ modes[request.mode] }} {{ request.scope?.headings?.join("、") ?? request.section }}
      <span v-if="request.scope?.startLine || request.scope?.endLine"> · 原文第 {{ request.scope.startLine ?? 1 }} 行至{{ request.scope.endLine ? `第 ${request.scope.endLine} 行` : '文末' }}</span>
      <span v-if="request.startLine"> · 原文第 {{ request.startLine }}–{{ request.endLine }} 行</span>
      <span v-if="request.targetCount"> · 目标 {{ request.targetCount }} 张</span>
    </p>
    <p v-if="preview && request?.mode === 'regenerate'" class="mt-2 text-[12px]">
      差异预览 · 范围内原有卡片共 {{ preview.retained }} 张，{{ preview.comparisons.length }} 张仅供对照。采纳只会新增卡片，旧卡与复习历史保持不变。
    </p>
    <p v-for="(warning, i) in warnings" :key="i" class="mt-2 text-[12px] text-ink-3">{{ warning }}</p>
    <p v-if="!cards.length && !preview?.comparisons.length" class="mt-2 text-[12px]">材料中没有足够的可用考点，可以补充笔记后重试。</p>
    <div ref="draftsScroll" class="soft-scrollbar mt-3 max-h-96 space-y-2 overflow-auto">
      <article v-for="row in preview?.comparisons" :key="row.draft.draftId" class="rounded border border-hairline p-3 text-[12px]">
        <p>{{ kindLabel(row.draft) }} · {{ row.draft.fields.front }}</p>
        <p v-if="row.outsideScope">与范围外的旧卡重复，已跳过</p>
        <p v-else-if="!row.changes.length">与旧卡一致</p>
        <div v-for="change in row.changes" :key="change.field" class="mt-1 whitespace-pre-wrap break-words">
          <p class="text-ink-3">原{{ labels[change.field] }} · {{ change.before || '空' }}</p>
          <p>新{{ labels[change.field] }} · {{ change.after || '空' }}</p>
        </div>
      </article>
      <label v-for="card in cards" :key="card.draftId" class="flex items-start gap-3 rounded border border-hairline bg-bg-paper p-3 text-[12px]">
        <input v-model="selected" type="checkbox" class="mt-1" :value="card.draftId" :disabled="disabled || adopted.includes(card.draftId)" />
        <span class="min-w-0 flex-1 break-words">
          <span class="block text-ink-3">{{ kindLabel(card) }} · {{ adopted.includes(card.draftId) ? '已处理' : '新增' }}</span>
          <span class="block whitespace-pre-wrap font-medium">{{ card.fields.front }}</span>
          <span class="mt-1 block whitespace-pre-wrap leading-6 text-ink-2">{{ card.fields.back }}</span>
          <span v-if="card.fields.detail" class="block text-ink-3">{{ card.fields.detail }}<PhoneticAudio v-if="isPhonetic(card.fields.detail)" :word="card.fields.back" /></span>
          <template v-for="key in extras" :key="key">
            <span v-if="card.fields[key]" class="block whitespace-pre-wrap text-ink-3">{{ labels[key] }} · {{ card.fields[key] }}</span>
          </template>
        </span>
      </label>
    </div>
    <VirtualScrollbar :target="draftsScroll" />
  </section>
</template>
