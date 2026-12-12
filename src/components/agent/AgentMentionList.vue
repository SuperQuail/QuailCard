<script setup lang="ts">
import { watch } from "vue";
import type { MentionCandidate } from "./agentMentionCandidates";
import { MENTION_ICONS, MENTION_KIND_LABELS } from "./agentMentionIcons";

/**
 * `@` 引用候选浮层。
 *
 * 纯展示：只接收候选与高亮下标，选中与悬停都以事件回传，键盘与光标由输入框负责。
 * 用 mousedown 阻止默认行为，保证点击候选时输入框不失焦、光标不丢失。
 */
const props = defineProps<{
  candidates: MentionCandidate[];
  activeIndex: number;
  /** 当前关键词，用于区分「暂无资料」与「没有匹配」。 */
  query: string;
  /** 知识库里是否存在任何可引用资料。 */
  hasDocuments: boolean;
  /** 浮层 id，供输入框 aria-controls / aria-activedescendant 关联。 */
  listId: string;
}>();
const emit = defineEmits<{ select: [index: number]; hover: [index: number] }>();

/** 选项 id：与输入框的 aria-activedescendant 对应。 */
function optionId(index: number): string {
  return `${props.listId}-option-${index}`;
}
/** 最近使用分组只在关键词为空时出现，且只在第一项之前渲染一次。 */
function showRecentHeader(index: number): boolean {
  const item = props.candidates[index];
  return !!item?.recent && !props.candidates[index - 1]?.recent;
}
/** 存在最近使用分组时，其余候选归入「全部资料」。 */
function showAllHeader(index: number): boolean {
  const item = props.candidates[index];
  return !!item && !item.recent && !!props.candidates[index - 1]?.recent;
}
/** 键盘移动高亮时把当前项滚进视口；测试环境没有布局，方法可能缺失。 */
watch(() => props.activeIndex, () => {
  const element = typeof document === "undefined" ? null : document.getElementById(optionId(props.activeIndex));
  element?.scrollIntoView?.({ block: "nearest" });
});
</script>

<template>
  <div :id="listId" role="listbox" aria-label="引用候选" class="mention-popover max-h-[min(320px,45vh)] overflow-y-auto rounded-2xl border border-hairline bg-bg-paper p-1.5 shadow-[0_10px_30px_rgb(0_0_0/0.12)]">
    <template v-for="(item, index) in candidates" :key="item.path">
      <p v-if="showRecentHeader(index)" class="px-2 pb-1 pt-1.5 text-[11px] text-ink-3">最近使用</p>
      <p v-else-if="showAllHeader(index)" class="px-2 pb-1 pt-1.5 text-[11px] text-ink-3">全部资料</p>
      <div :id="optionId(index)" role="option" :aria-selected="index === activeIndex" :title="`${MENTION_KIND_LABELS[item.kind]} · ${item.path}`"
        class="flex items-center gap-2 rounded-xl px-2 py-1.5 text-[13px] transition-colors"
        :class="[index === activeIndex ? 'bg-bg-active text-ink' : 'text-ink-2 hover:bg-bg-hover', item.selected ? 'opacity-60' : '']"
        @mousedown.prevent="emit('select', index)" @mouseenter="emit('hover', index)">
        <component :is="MENTION_ICONS[item.kind]" :size="15" class="shrink-0 text-ink-3" />
        <span class="min-w-0 truncate">{{ item.label }}</span>
        <span v-if="item.parent" class="ml-auto min-w-0 max-w-[45%] truncate text-[11px] text-ink-3">{{ item.parent }}</span>
        <span v-if="item.selected" class="shrink-0 rounded bg-bg-side px-1 text-[10px] text-ink-3">已引用</span>
      </div>
    </template>
    <p v-if="!candidates.length" class="px-2 py-3 text-[13px] text-ink-2" role="status">
      {{ hasDocuments ? '没有匹配的资料' : '知识库中暂无资料' }}
    </p>
  </div>
</template>

<style scoped>
/* 浮层必须脱离文档流：出现与消失都不能改变输入框高度，避免挤版。 */
.mention-popover {
  position: absolute;
  left: 0;
  right: 0;
  bottom: calc(100% + 8px);
  z-index: 30;
}
</style>
