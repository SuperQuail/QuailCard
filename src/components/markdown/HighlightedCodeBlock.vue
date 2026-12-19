<script setup lang="ts">
import { languages } from "@codemirror/language-data";
import { classHighlighter, highlightTree } from "@lezer/highlight";
import { computed, ref, watch } from "vue";
import { copyText } from "../../utils/clipboard";

/**
 * 轻量只读代码块渲染器（复习卡片与 Agent 对话共用）：
 * 复用 @codemirror/language-data 语法高亮、显示语言标签并提供一键复制。
 */
const props = defineProps<{
  code: string;
  language?: string;
  compact?: boolean;
}>();

interface HighlightPiece {
  text: string;
  className: string;
}

const copied = ref(false);
const pieces = ref<HighlightPiece[]>([{ text: props.code, className: "" }]);
const displayLang = computed(() => props.language?.trim() || "text");
let renderSeq = 0;

/** 按语言名异步载入对应 Lezer 解析器并拆成高亮片段；无匹配语言时安全回退纯文本。 */
async function updateHighlight(): Promise<void> {
  const seq = ++renderSeq;
  const source = props.code;
  const langName = props.language?.trim() ?? "";
  if (!langName || !source) {
    pieces.value = [{ text: source, className: "" }];
    return;
  }
  const desc = languages.find(
    (entry) => entry.name.toLowerCase() === langName.toLowerCase()
      || entry.alias.some((alias) => alias.toLowerCase() === langName.toLowerCase()),
  );
  if (!desc) {
    pieces.value = [{ text: source, className: "" }];
    return;
  }
  try {
    const support = await desc.load();
    if (seq !== renderSeq) return;
    const tree = support.language.parser.parse(source);
    const next: HighlightPiece[] = [];
    let cursor = 0;
    highlightTree(tree, classHighlighter, (from, to, classes) => {
      if (from > cursor) next.push({ text: source.slice(cursor, from), className: "" });
      next.push({ text: source.slice(from, to), className: classes });
      cursor = to;
    });
    if (cursor < source.length) next.push({ text: source.slice(cursor), className: "" });
    pieces.value = next.length > 0 ? next : [{ text: source, className: "" }];
  } catch {
    if (seq === renderSeq) {
      pieces.value = [{ text: source, className: "" }];
    }
  }
}

watch(() => [props.code, props.language], () => { void updateHighlight(); }, { immediate: true });

/** 复制纯代码正文，1.8 秒后自动恢复文案。 */
async function copyCode(): Promise<void> {
  try {
    if (!(await copyText(props.code))) throw new Error("copy failed");
    copied.value = true;
    window.setTimeout(() => { copied.value = false; }, 1800);
  } catch {
    copied.value = false;
  }
}
</script>

<template>
  <section class="max-w-full overflow-hidden rounded-lg border border-hairline bg-code-bg font-mono">
    <div class="flex items-center justify-between border-b border-hairline px-3 py-1 font-sans text-[11px] text-ink-3">
      <span>{{ displayLang }}</span>
      <button
        type="button"
        class="rounded px-1.5 py-0.5 text-[11px] text-ink-2 transition hover:bg-bg-hover hover:text-ink"
        @click="void copyCode()"
      >
        {{ copied ? "已复制" : "复制" }}
      </button>
    </div>
    <pre
      class="m-0 max-w-full overflow-x-auto text-ink"
      :class="compact ? 'p-3 text-[12px] leading-5' : 'p-4 text-[13px] leading-6'"
    ><code><template v-for="(piece, idx) in pieces" :key="idx"><span v-if="piece.className" :class="piece.className">{{ piece.text }}</span><template v-else>{{ piece.text }}</template></template></code></pre>
  </section>
</template>
