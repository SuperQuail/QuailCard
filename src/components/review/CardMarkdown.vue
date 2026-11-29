<script setup lang="ts">
import { computed } from "vue";
import { listMarker, parseNoteBlocks } from "../../markdown/model";
import type { HeadingLevel } from "../../markdown/types";
import AgentMarkdownTable from "../agent/AgentMarkdownTable.vue";
import RichText from "../agent/RichText.vue";
import HighlightedCodeBlock from "../markdown/HighlightedCodeBlock.vue";

/**
 * 复习卡片富文本渲染器：复用笔记块级解析、行内排版、表格、语法高亮代码块与 KaTeX 公式。
 *
 * 契约：只渲染纯文本排版与安全语法，不加载远程图片，也不承载业务跳转。
 * 单段普通文本遵循 align，包含列表/代码块/表格或多段时自动左对齐以便扫读。
 */
const props = withDefaults(defineProps<{
  text: string;
  align?: "left" | "center";
  size?: "title" | "body" | "compact";
}>(), {
  align: "left",
  size: "body",
});

const blocks = computed(() => parseNoteBlocks(props.text));
const isCenteredPlain = computed(() => (
  props.align === "center"
  && blocks.value.length === 1
  && blocks.value[0].type === "p"
));
const sizeClass = computed(() => {
  if (props.size === "title") return "space-y-3 text-[20px] leading-8 font-semibold text-ink";
  if (props.size === "compact") return "space-y-2 text-[13px] leading-6";
  return "space-y-2.5 text-[15px] leading-7";
});

/** 按标题级数给出与主编辑器呼应的层次字号。 */
function headingLevelClass(level: HeadingLevel): string {
  const scales: Record<HeadingLevel, string> = {
    1: "text-[1.35em] font-bold text-ink mt-2",
    2: "text-[1.2em] font-bold text-ink mt-1.5",
    3: "text-[1.08em] font-semibold text-ink mt-1",
    4: "text-[1.02em] font-semibold text-ink",
    5: "text-[0.98em] font-semibold text-ink",
    6: "text-[0.94em] font-semibold text-ink-2",
  };
  return scales[level];
}
</script>

<template>
  <div
    class="min-w-0 [overflow-wrap:anywhere]"
    :class="[
      sizeClass,
      isCenteredPlain ? 'text-center' : 'text-left',
    ]"
  >
    <template v-for="(block, index) in blocks" :key="index">
      <hr v-if="block.type === 'hr'" class="border-hairline" />
      <AgentMarkdownTable
        v-else-if="block.type === 'table'"
        :header="block.header"
        :rows="block.rows"
        :alignments="block.alignments"
      />
      <ul v-else-if="block.type === 'list'" class="list-none space-y-1 p-0">
        <li
          v-for="(item, itemIndex) in block.items"
          :key="itemIndex"
          class="flex gap-2"
          :style="{ paddingLeft: `${item.depth * 18}px` }"
        >
          <span class="shrink-0 text-ink-3">{{ listMarker(item) }}</span>
          <span class="min-w-0 flex-1" :class="{ 'line-through text-ink-3': item.task === true }"><RichText :text="item.text" /></span>
        </li>
      </ul>
      <HighlightedCodeBlock
        v-else-if="block.type === 'code'"
        :code="block.text"
        :language="block.language"
        compact
      />
      <div
        v-else
        class="whitespace-pre-wrap"
        :class="[
          block.type === 'heading' ? headingLevelClass(block.level) : '',
          block.type === 'quote' ? 'border-l-2 border-accent pl-3 text-ink-2 italic' : '',
        ]"
      >
        <RichText :text="block.text" />
      </div>
    </template>
  </div>
</template>
