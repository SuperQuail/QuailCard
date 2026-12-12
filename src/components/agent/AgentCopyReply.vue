<script setup lang="ts">
import { ref, onBeforeUnmount } from "vue";
import { Copy, Check } from "@lucide/vue";
const props = defineProps<{ text: string }>();
const feedback = ref('');
let timer: ReturnType<typeof setTimeout> | undefined;
/** 复制保留 Markdown 原文，不拼接按钮文字或流式动画节点。 */
async function copy(): Promise<void> {
  try { await navigator.clipboard.writeText(props.text); feedback.value = '已复制'; }
  catch { feedback.value = '未能复制，请手动选择文字'; }
  clearTimeout(timer);
  timer = setTimeout(() => { feedback.value = ''; }, 1800);
}
onBeforeUnmount(() => clearTimeout(timer));
</script>
<template>
  <button type="button" aria-label="复制整条回复" title="复制整条回复" class="mt-1 inline-flex items-center gap-1 rounded-lg p-1.5 text-xs text-ink-3 hover:bg-bg-hover hover:text-ink" @click="copy">
    <Check v-if="feedback === '已复制'" :size="14" /><Copy v-else :size="14" /><span aria-live="polite">{{ feedback }}</span>
  </button>
</template>
