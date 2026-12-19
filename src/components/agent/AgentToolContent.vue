<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { ArrowDown, ArrowUp, X } from "@lucide/vue";
import { copyText } from "../../utils/clipboard";

const props = defineProps<{ value: unknown; fullscreen: boolean; raw: boolean; searching: boolean }>();
const emit = defineEmits<{ closeSearch: [] }>();
const search = ref<HTMLInputElement>();
const query = ref("");
const feedback = ref("");
let feedbackTimer: ReturnType<typeof setTimeout> | undefined;
/** 搜索只在主动打开时取焦点，收起后不再保留高亮或定位。 */
watch(() => props.searching, enabled => {
  if (enabled) search.value?.focus();
  else query.value = "";
}, { flush: "post", immediate: true });
onBeforeUnmount(() => clearTimeout(feedbackTimer));
const offset = ref(0);
const hit = ref(-1);
const viewer = ref<HTMLElement>();
const size = 6000;
/** 字符串原文保留换行，结构化值只能还原为紧凑 JSON。 */
const text = computed(() => {
  if (typeof props.value === "string") {
    if (props.raw) return props.value;
    try { return JSON.stringify(JSON.parse(props.value), null, 2); }
    catch { return props.value; }
  }
  return JSON.stringify(props.value, null, props.raw ? undefined : 2) ?? "";
});
/** 窗口边界不拆开代理对。 */
function boundary(index: number) {
  const code = text.value.charCodeAt(index);
  return code >= 0xdc00 && code <= 0xdfff ? index - 1 : index;
}
const end = computed(() => boundary(Math.min(offset.value + size, text.value.length)));
/** 搜索全文但一次仅定位一处，避免高频词产生海量匹配节点。 */
async function locate(direction: -1 | 0 | 1) {
  const source = text.value;
  const needle = query.value;
  let index = -1;
  if (needle && direction === -1) {
    if (hit.value > 0) index = source.lastIndexOf(needle, hit.value - 1);
    if (index < 0) index = source.lastIndexOf(needle);
  } else if (needle) {
    index = source.indexOf(needle, direction ? hit.value + 1 : 0);
    if (index < 0) index = source.indexOf(needle);
  }
  hit.value = index;
  offset.value = boundary(Math.max(0, index - 240));
  await nextTick();
  const mark = viewer.value?.querySelector("mark");
  if (viewer.value) viewer.value.scrollTop = mark ? Math.max(0, mark.offsetTop - 50) : 0;
}
watch([query, text], () => { feedback.value = ""; void locate(0); });
/** 手动翻页时取消当前定位，保留关键词供再次查找。 */
function page(start: number) {
  offset.value = boundary(Math.max(0, start));
  hit.value = -1;
  if (viewer.value) viewer.value.scrollTop = 0;
}
/** 每次只分词当前窗口；样式由固定类别决定，文本始终走 Vue 转义。 */
function tokens(value: string) {
  if (props.raw) return [{ kind: "plain", value }];
  const parts = value.split(/("(?:[^"\\]|\\.)*"\s*:?|\b(?:true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/g);
  return parts.map((part, index) => ({ value: part, kind: index % 2 === 0 ? "plain"
    : part.endsWith(":") ? "key" : part.startsWith('"') ? "string" : "literal" }));
}
const visible = computed(() => {
  const start = offset.value;
  const stop = end.value;
  if (hit.value < start) return tokens(text.value.slice(start, stop));
  const after = hit.value + query.value.length;
  return [...tokens(text.value.slice(start, hit.value)), { kind: "match", value: query.value }, ...tokens(text.value.slice(after, stop))];
});
/** 复制完整视图，剪贴板权限错误不泄漏内容。 */
async function copy() {
  const source = text.value;
  try {
    if (!(await copyText(source))) throw new Error("copy failed");
    if (viewer.value && text.value === source) showFeedback("已复制");
  } catch { if (viewer.value && text.value === source) showFeedback("复制失败"); }
}
/** 反馈就地替换复制图标，连续点击时由最后一次操作决定消失时间。 */
function showFeedback(message: string) {
  clearTimeout(feedbackTimer);
  feedback.value = message;
  feedbackTimer = setTimeout(() => { feedback.value = ""; }, 1800);
}
defineExpose({ copy, feedback });
</script>
<template>
  <div v-if="searching" class="controls find" role="search">
    <input ref="search" v-model="query" type="search" aria-label="搜索全文" placeholder="搜索全文" maxlength="512"
      @keydown.enter.prevent="locate($event.shiftKey ? -1 : 1)" />
    <template v-if="query">
      <span v-if="hit < 0 && !text.includes(query)" role="status">未找到</span>
      <button type="button" title="上一处" aria-label="上一处" @click="locate(-1)"><ArrowUp :size="14" /></button>
      <button type="button" title="下一处" aria-label="下一处" @click="locate(1)"><ArrowDown :size="14" /></button>
    </template>
    <button type="button" title="关闭搜索" aria-label="关闭搜索" @click="emit('closeSearch')"><X :size="14" /></button>
  </div>
  <pre ref="viewer" :class="{ large: fullscreen }" tabindex="0"><template v-for="(part, i) in visible" :key="i"><mark v-if="part.kind === 'match'">{{ part.value }}</mark><span v-else :class="part.kind">{{ part.value }}</span></template></pre>
  <div v-if="text.length > size" class="controls pages">
    <button type="button" :disabled="!offset" @click="page(offset - size)">上一段</button>
    <span>{{ offset + 1 }}–{{ end }} / {{ text.length }}</span>
    <button type="button" :disabled="end >= text.length" @click="page(end)">下一段</button>
  </div>
</template>
<style scoped>
.controls { display: flex; align-items: center; gap: 4px; color: var(--qc-ink-2); font-size: 12px; }
.find { margin-bottom: 8px; }
.pages { flex-wrap: wrap; justify-content: space-between; margin-top: 6px; font-variant-numeric: tabular-nums; }
.controls button { display: grid; place-items: center; min-width: 26px; height: 26px; border-radius: 6px; padding: 0 4px; }
.controls button:hover:not(:disabled) { background: var(--qc-bg-hover); color: var(--qc-ink); }
button:disabled { opacity: .5; }
input { min-width: 0; flex: 1; padding: 4px 8px; border: 1px solid var(--qc-hairline); border-radius: 6px; color: var(--qc-ink); }
pre { position: relative; white-space: pre-wrap; overflow-wrap: anywhere; overflow: auto; max-height: 300px; padding: 10px 12px; margin: 0; font: 12px/20px var(--font-mono); border-radius: 7px; background: var(--qc-code-bg); color: var(--qc-ink); user-select: text; }
pre:focus-visible { outline: 2px solid var(--qc-accent); outline-offset: -2px; }
pre.large { max-height: calc(var(--qc-vv-height, 100dvh) - 180px); min-height: 100px; font-size: 13px; line-height: 1.7; }
.key { color: var(--qc-accent-strong); font-weight: 500; }
.string { color: var(--qc-success); }
.literal { color: var(--qc-warning); }
mark { color: var(--qc-ink); background: var(--qc-highlight-bg); }
</style>
