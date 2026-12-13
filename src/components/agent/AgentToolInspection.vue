<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from "vue";
import { Check, Copy, Ellipsis, Minimize2, Search } from "@lucide/vue";
import type { AgentToolDelivery, AgentToolDetail } from "../../domain/agent";
import { deliveryLabels, useAgentToolInspection } from "../../services/agentToolInspection";
import AgentToolContent from "./AgentToolContent.vue";

const props = defineProps<{
  sessionId: string; targetId: string; rowId: string; state: string; delivery: AgentToolDelivery; durationMs?: number;
  fields: AgentToolDetail[]; toolName: string;
}>();
const { detail, failed, retry } = useAgentToolInspection(props);
const tabs = { arguments: "参数", result: "结果", sent: "发给 AI" } as const;
type Tab = keyof typeof tabs;
const tab = ref<Tab>(props.state === "error" ? "result" : "arguments");
const panelId = useId();
const panel = ref<HTMLElement>();
const viewer = ref<InstanceType<typeof AgentToolContent>>();
const moreButton = ref<HTMLButtonElement>();
const searchButton = ref<HTMLButtonElement>();
const exitButton = ref<HTMLButtonElement>();
const fullscreen = ref(false), menu = ref(false), fieldsOpen = ref(false);
const raw = ref(false), searching = ref(false), compare = ref(false);
/** 只比较顶层参数，嵌套对象整体呈现，避免大数组逐项建树。 */
function differences(previous: unknown, current: unknown) {
  if (!previous || !current || typeof previous !== "object" || typeof current !== "object"
    || Array.isArray(previous) || Array.isArray(current)) {
    return JSON.stringify(previous) === JSON.stringify(current) ? "参数无变化" : { 上次: previous, 本次: current };
  }
  const before = previous as Record<string, unknown>;
  const after = current as Record<string, unknown>;
  const changes = [];
  for (const key of new Set([...Object.keys(before), ...Object.keys(after)])) {
    if (!Object.prototype.hasOwnProperty.call(before, key)) changes.push({ 新增: key, 本次: after[key] });
    else if (!Object.prototype.hasOwnProperty.call(after, key)) changes.push({ 删除: key, 上次: before[key] });
    else if (JSON.stringify(before[key]) !== JSON.stringify(after[key])) changes.push({ 修改: key, 上次: before[key], 本次: after[key] });
  }
  return changes.length ? changes : "参数无变化";
}
const canCompare = computed(() => tab.value === "arguments" && detail.value?.arguments !== undefined
  && !detail.value.partialArguments && detail.value.previousArguments !== undefined);
const content = computed(() => compare.value && canCompare.value
  ? differences(detail.value?.previousArguments, detail.value?.arguments) : detail.value?.[tab.value]);
/** 只在相关页签展示统计。卡片的分页标记并不意味着发送给模型的内容被裁掉。 */
const caption = computed(() => {
  const data = detail.value;
  if (!data) return "";
  const parts: string[] = [];
  if (tab.value === "arguments" && data.partialArguments && data.arguments !== undefined) parts.push("只保留了部分参数");
  if (tab.value === "result" && data.result !== undefined) {
    if (data.resultChars !== undefined) parts.push(`${data.resultChars} 字符`);
    if (data.imageCount) parts.push(`${data.imageCount} 张图片`);
    if (data.truncated) {
      const moreCards = ["list_cards", "get_cards", "search_cards"].includes(props.toolName)
        && props.fields.some(field => field.label === "结果已截断" && field.value === "是");
      parts.push(moreCards ? "还有下一页" : "展示内容已截断");
    }
  }
  if (tab.value === "sent" && data.sent !== undefined) {
    parts.push(`首次后续请求 · ${deliveryLabels[data.delivery]}`);
    if (data.sentChars !== undefined) parts.push(`${data.sentChars} 字符`);
    if (data.sentImageCount) parts.push(`${data.sentImageCount} 张图片`);
  }
  const duration = data.durationMs ?? props.durationMs;
  if (tab.value !== "sent" && duration !== undefined) parts.push(`耗时 ${duration} ms`);
  return parts.join(" · ");
});
/** 发送状态没有证据时不暗示发了零字符，也不借用执行结果作为回传内容。 */
const emptyLabel = computed(() => {
  if (tab.value === "sent" && detail.value) {
    const status = detail.value.delivery;
    if (status === "unknown") return "缺少发送历史依据，无法确认当时发给 AI 的内容。";
    return `首次后续请求 · ${deliveryLabels[status]}`;
  }
  if (tab.value === "result" && props.state === "running") return "等待执行结果…";
  return tab.value === "arguments" ? "这条记录没有可展示的参数。" : "这条记录没有可展示的结果。";
});
/** 运行中已经展开的行在失败时也直接定位到结果，后续刷新不打断手动切换。 */
watch(() => props.state, state => { if (state === "error") tab.value = "result"; });
watch(tab, () => { compare.value = false; raw.value = false; searching.value = false; menu.value = false; fieldsOpen.value = false; });
/** 页签只占一个 Tab 停靠点，方向键切换内容时保持键盘焦点。 */
function moveTab(event: KeyboardEvent) {
  const names = Object.keys(tabs) as Tab[];
  const i = names.indexOf(tab.value);
  const indexes: Record<string, number> = { ArrowLeft: (i + names.length - 1) % names.length, ArrowRight: (i + 1) % names.length, Home: 0, End: names.length - 1 };
  const index = indexes[event.key];
  if (typeof index !== "number") return;
  event.preventDefault();
  tab.value = names[index];
  void nextTick(() => panel.value?.querySelector<HTMLButtonElement>('[aria-selected="true"]')?.focus());
}
/** 外部点击或键盘离开时关闭菜单，内部切换焦点仍可操作。 */
function leaveMenu(event: FocusEvent) {
  if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null)) menu.value = false;
}
/** 切换展示选项不重取详情，完成后把焦点送回触发按钮。 */
function closeMenu() {
  menu.value = false;
  moreButton.value?.focus({ preventScroll: true });
}
/** 关闭搜索时恢复入口焦点，避免键盘落回整个对话。 */
function closeSearch() {
  searching.value = false;
  searchButton.value?.focus({ preventScroll: true });
}
/** 全屏保留当前页、搜索命中与滚动位置，并在传送后重新定位焦点。 */
function toggleFullscreen() {
  menu.value = false;
  fullscreen.value = !fullscreen.value;
  void nextTick(() => (fullscreen.value ? exitButton : moreButton).value?.focus({ preventScroll: true }));
}
/** Esc 优先收起当前操作，不向下层工作区传递取消事件。 */
function dismiss() {
  if (menu.value) closeMenu();
  else if (searching.value) closeSearch();
  else if (fullscreen.value) toggleFullscreen();
}
/** 全屏下限制键盘焦点，避免误操作被遮住的聊天按钮。 */
function keepFocus(event: KeyboardEvent) {
  if (!fullscreen.value || !panel.value) return;
  const targets = panel.value.querySelectorAll<HTMLElement>('button:not(:disabled):not([tabindex="-1"]), input, [tabindex="0"]');
  const start = targets[0], end = targets[targets.length - 1];
  if (event.target !== (event.shiftKey ? start : end)) return;
  event.preventDefault();
  (event.shiftKey ? end : start)?.focus();
}
</script>

<template>
  <Teleport to="body" :disabled="!fullscreen">
    <section ref="panel" class="inspection" :class="{ fullscreen }" :role="fullscreen ? 'dialog' : 'region'"
      :aria-modal="fullscreen || undefined" aria-label="工具调用详情" @keydown.esc.stop.prevent="dismiss" @keydown.tab="keepFocus">
      <div v-if="failed" class="notice" role="alert">工具详情加载失败。<button type="button" @click="retry">重试</button></div>
      <p v-else-if="!detail" class="notice" role="status">正在加载工具详情…</p>
      <div v-else class="toolbar">
        <div role="tablist" aria-label="工具数据" @keydown="moveTab">
          <button v-for="(label, key) in tabs" :id="`${panelId}-${key}`" :key="key" type="button" role="tab" :aria-selected="tab === key"
            :aria-controls="panelId" :tabindex="tab === key ? 0 : -1" @click="tab = key">{{ label }}</button>
        </div>
        <div class="actions">
          <template v-if="content !== undefined">
            <button ref="searchButton" type="button" aria-label="搜索全文" title="搜索全文" :aria-expanded="searching" @click="searching = !searching"><Search :size="15" /></button>
            <button type="button" aria-label="复制" :title="viewer?.feedback || '复制'" @click="viewer?.copy()"><Check v-if="viewer?.feedback === '已复制'" :size="15" class="copied" /><Copy v-else :size="15" /></button>
          </template>
          <div class="more" @focusout="leaveMenu">
            <button ref="moreButton" type="button" aria-label="更多操作" title="更多操作" :aria-expanded="menu" @click="menu = !menu"><Ellipsis :size="16" /></button>
            <div v-if="menu" class="choices" role="group" aria-label="详情操作">
              <button v-if="content !== undefined" type="button" @click="raw = !raw; closeMenu()">{{ raw ? '格式化' : '原文' }}</button>
              <button v-if="canCompare" type="button" @click="compare = !compare; closeMenu()">{{ compare ? '返回本次参数' : '与上次同名工具比较' }}</button>
              <button v-if="fields.length" type="button" @click="fieldsOpen = !fieldsOpen; closeMenu()">{{ fieldsOpen ? '隐藏摘要字段' : '查看摘要字段' }}</button>
              <button type="button" @click="toggleFullscreen">{{ fullscreen ? '退出全屏' : '全屏' }}</button>
            </div>
          </div>
        </div>
      </div>
      <button v-if="fullscreen" ref="exitButton" type="button" class="exit" aria-label="退出全屏" title="退出全屏 (Esc)" @click="toggleFullscreen"><Minimize2 :size="16" /></button>
      <dl v-if="(fieldsOpen || failed) && fields.length">
        <template v-for="(field, index) in fields" :key="index"><dt>{{ field.label }}</dt><dd>{{ field.value }}</dd></template>
      </dl>
      <div v-if="detail" :id="panelId" role="tabpanel" :aria-labelledby="`${panelId}-${tab}`">
        <div v-if="compare && canCompare" class="compare">与上次的差异<button type="button" @click="compare = false">返回本次参数</button></div>
        <div v-if="tab === 'result' && detail.thumbnails.length" class="pictures">
          <img v-for="(url, index) in detail.thumbnails" :key="index" :src="url" loading="lazy" alt="工具结果缩略图" />
        </div>
        <AgentToolContent v-if="content !== undefined" :key="tab + compare" ref="viewer" :value="content" :fullscreen="fullscreen"
          :raw="raw" :searching="searching" @close-search="closeSearch" />
        <p v-else class="empty">{{ emptyLabel }}</p>
        <span class="sr-only" role="status">{{ viewer?.feedback }}</span>
        <div v-if="caption || viewer?.feedback === '复制失败'" class="caption">
          <span v-if="viewer?.feedback === '复制失败'" class="copy-error">复制失败</span>{{ caption }}
        </div>
      </div>
    </section>
  </Teleport>
</template>

<style scoped>
.inspection { position: relative; min-width: 0; container: inspect / inline-size; font-size: 12px; color: var(--qc-ink); overflow-wrap: anywhere; }
.inspection.fullscreen { position: fixed; inset: 0; z-index: 10000; background: var(--qc-bg); padding: 12px 20px 20px; overflow: auto; }
.fullscreen .toolbar { padding-right: 32px; }
.fullscreen .exit { position: absolute; top: 18px; right: 20px; }
.toolbar, [role="tablist"], .actions, .pictures, .caption, .compare { display: flex; align-items: center; }
.toolbar { min-height: 40px; justify-content: space-between; column-gap: 8px; flex-wrap: wrap; }
[role="tablist"] { gap: 18px; }
[role="tab"] { position: relative; height: 40px; color: var(--qc-ink-2); font-size: 13px; white-space: nowrap; }
[role="tab"]:hover, [role="tab"][aria-selected="true"] { color: var(--qc-ink); }
[role="tab"][aria-selected="true"] { font-weight: 550; }
[role="tab"][aria-selected="true"]::after { content: ""; position: absolute; inset: auto 0 4px; height: 2px; background: currentColor; border-radius: 2px; }
.actions { margin-left: auto; }
.actions button, .exit { display: grid; place-items: center; height: 28px; min-width: 28px; color: var(--qc-ink-2); border-radius: 6px; }
.actions button:hover, .actions button[aria-expanded="true"], .exit:hover { background: var(--qc-bg-hover); color: var(--qc-ink); }
.copied { color: var(--qc-success); }
.more { position: relative; }
.choices { position: absolute; inset: calc(100% + 4px) 0 auto auto; z-index: 4; display: grid; width: max-content; min-width: 116px; padding: 4px; border: 1px solid var(--qc-hairline); border-radius: 8px; background: var(--qc-bg-paper); box-shadow: 0 4px 14px #0000000d; }
.choices button { justify-items: start; padding: 0 10px; font-size: 13px; }
.notice { padding-top: 10px; color: var(--qc-ink-2); }
.notice button, .compare button { color: var(--qc-accent-strong); margin-left: 8px; }
.notice button:hover, .compare button:hover { text-decoration: underline; }
.empty, .compare { padding: 6px 0; color: var(--qc-ink-2); }
.caption { justify-content: flex-end; gap: 8px; padding-top: 6px; min-height: 22px; color: var(--qc-ink-2); font-size: 12px; line-height: 16px; font-variant-numeric: tabular-nums; }
.copy-error { color: var(--qc-danger); margin-right: auto; flex: none; }
dl { display: grid; grid-template-columns: fit-content(40%) minmax(0, 1fr); gap: 4px 12px; color: var(--qc-ink-2); margin: 4px 0 10px; }
dd { white-space: pre-wrap; color: var(--qc-ink); }
.pictures { flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
img { width: 100px; height: 80px; object-fit: contain; border-radius: 6px; }
[role="alert"] { color: var(--qc-danger); }
@container inspect (max-width: 340px) {
  [role="tablist"] { gap: 12px; }
  [role="tab"] { font-size: 12px; }
  .actions button { min-width: 26px; }
}
</style>
