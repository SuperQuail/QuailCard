<script setup lang="ts">
import { Brain, Moon, Sun } from "@lucide/vue";
import { computed } from "vue";
import type { McpStatus } from "../domain/types";

const props = withDefaults(defineProps<{
  vaultName: string;
  wordCount: number;
  dueCount: number;
  noteTitle: string;
  dark: boolean;
  /** 计数单位：Markdown 正文用「字」，单词组用「词」。 */
  wordUnit?: string;
  /** 选区非空字数；0 时隐藏不占底栏宽度。 */
  selectionCount?: number;
  /** 光标所在行号（1 起始）；0 时隐藏。 */
  cursorLine?: number;
  /** 光标所在列号（1 起始）。 */
  cursorCol?: number;
  /** Markdown 正文时显示预计阅读时长。 */
  showReadingTime?: boolean;
  /** 本机 MCP 服务运行态；未传入时不显示指示项，保持组件向后兼容。 */
  mcpStatus?: McpStatus | null;
}>(), { wordUnit: "字", selectionCount: 0, cursorLine: 0, cursorCol: 0, showReadingTime: false, mcpStatus: null });

const emit = defineEmits<{ "toggle-theme": []; "open-mcp": [] }>();

/** 粗略阅读时长：按中英混排每分钟 350 字估算，非空正文至少 1 分钟。 */
const readingMinutes = computed(() => (
  props.showReadingTime && props.wordCount > 0 ? Math.max(1, Math.ceil(props.wordCount / 350)) : 0
));

/** 从运行中的端点提取简短端口标签，保持底栏克制不拥挤。 */
const mcpLabel = computed(() => {
  if (!props.mcpStatus) return "";
  if (props.mcpStatus.running) {
    const match = props.mcpStatus.endpoint?.match(/:(\d+)\//);
    return match ? `MCP :${match[1]}` : "MCP";
  }
  return props.mcpStatus.error ? "MCP 异常" : "MCP 已停";
});

/** 底栏 MCP 按钮悬浮提示。 */
const mcpTitle = computed(() => {
  if (!props.mcpStatus) return "";
  if (props.mcpStatus.running) {
    return `本机 MCP 运行中（${props.mcpStatus.endpoint ?? ""}），点击前往设置管理或复制配置`;
  }
  if (props.mcpStatus.error) {
    return `MCP 启动失败：${props.mcpStatus.error}`;
  }
  return "本机 MCP 未启动，点击前往设置管理";
});
</script>

<template>
  <!-- 底部状态栏：极简、克制的元信息 -->
  <footer class="qc-status-safe flex h-7 shrink-0 items-center justify-between border-t border-hairline bg-bg-side px-3 text-[10px] text-ink-3">
    <span class="truncate">{{ vaultName }}<span v-if="noteTitle" class="mx-1">/</span><span v-if="noteTitle" class="text-ink-2">{{ noteTitle }}</span></span>
    <span class="flex shrink-0 items-center gap-3">
      <span v-if="cursorLine > 0" class="font-mono text-ink-3" title="光标行列号">L{{ cursorLine }}:{{ cursorCol }}</span>
      <span v-if="selectionCount > 0" class="text-ink-2">已选 {{ selectionCount }} {{ wordUnit }}</span>
      <span>{{ wordCount }} {{ wordUnit }}</span>
      <span v-if="readingMinutes > 0" title="预计阅读时长">约 {{ readingMinutes }} 分钟</span>
      <span class="flex items-center gap-1 text-accent-strong">
        <Brain :size="11" />今日待复习 {{ dueCount }}
      </span>
      <button
        v-if="mcpStatus"
        type="button"
        class="flex items-center gap-1 transition hover:text-ink"
        :title="mcpTitle"
        @click="emit('open-mcp')"
      >
        <span
          class="inline-block size-1.5 rounded-full"
          :class="mcpStatus.running ? 'bg-success' : mcpStatus.error ? 'bg-danger' : 'bg-ink-3/40'"
        />
        <span>{{ mcpLabel }}</span>
      </button>
      <button type="button" class="flex items-center gap-1 transition hover:text-ink" title="切换主题" @click="emit('toggle-theme')">
        <template v-if="dark"><Moon :size="11" />深色</template>
        <template v-else><Sun :size="11" />浅色</template>
      </button>
    </span>
  </footer>
</template>
