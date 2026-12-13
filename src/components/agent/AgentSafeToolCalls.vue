<script setup lang="ts">
import { computed, reactive, watch } from "vue";
import { Check, ChevronDown, ChevronLeft, ChevronRight, CircleAlert, CircleSlash, LoaderCircle } from "@lucide/vue";
import type { AgentMessage } from "../../domain/agent";
import { toolGroups, type ToolHistoryRow } from "../../domain/agentToolHistory";
import { toolAction } from "../../domain/agentToolSummary";
import { countOf, deliveryOf } from "../../services/agentToolInspection";
import AgentToolInspection from "./AgentToolInspection.vue";

const props = defineProps<{ message: AgentMessage; following?: AgentMessage[]; rootId?: string }>();
const labels = { running: "运行中", ok: "成功", error: "失败", cancelled: "已取消" };
const icons = { running: LoaderCircle, ok: Check, error: CircleAlert, cancelled: CircleSlash };
const expanded = reactive(new Set<string>());
const selected = reactive(new Map<string, string>());
const groups = computed(() => toolGroups(props.message, props.following, props.rootId));
/** 默认查看最近一次。展开后按公开身份固定本次选择，后续快照追加调用时不跳页。 */
const entries = computed(() => groups.value.map(calls => {
  const key = calls[0].key;
  const chosen = selected.get(key);
  const found = chosen ? calls.findIndex(call => call.key === chosen) : -1;
  const index = found < 0 ? calls.length - 1 : found;
  const row = calls[index];
  const title = calls.length > 1 ? toolAction(row.name) : row.title;
  const meta = calls.length > 1 ? `${calls.length} 次调用` : row.meta;
  return { key, calls, index, row, title, meta };
}));
/** 原生 details 支持鼠标和键盘；合起时卸载详情，避免保留大段结果。 */
function toggle(key: string, row: ToolHistoryRow, event: Event) {
  if ((event.currentTarget as HTMLDetailsElement).open) {
    expanded.add(key);
    selected.set(key, row.key);
  } else expanded.delete(key);
}
/** 下拉菜单和前后按钮只切换选中的一条，不批量请求整组。 */
function selectCall(calls: ToolHistoryRow[], index: number) {
  if (calls[index]) selected.set(calls[0].key, calls[index].key);
}
/** 仅首次失败时自动展开，用户收起后的普通刷新不再打开。 */
watch(groups, (next, previous) => {
  const old = new Map(previous?.map(([row]) => [row.key, row.state]));
  const present = new Set(next.map(([row]) => row.key));
  for (const key of expanded) if (!present.has(key)) expanded.delete(key);
  for (const key of selected.keys()) if (!present.has(key)) selected.delete(key);
  for (const [row] of next) if (row.state === "error" && old.get(row.key) !== "error") expanded.add(row.key);
}, { immediate: true });
</script>

<template>
  <div class="safe-tools" aria-label="工具执行摘要">
    <details v-for="{ key, calls, index, row, title, meta } in entries" :key="key" :data-state="row.state"
      :open="expanded.has(key)" @toggle="toggle(key, row, $event)">
      <summary :title="row.name">
        <component :is="icons[row.state]" :size="15" :stroke-width="2" class="state-icon" aria-hidden="true" />
        <span class="sr-only">{{ labels[row.state] }}</span>
        <span class="summary-title">{{ title }}</span>
        <span v-if="meta" class="summary-meta">{{ meta }}</span>
        <span v-if="title !== row.name" class="tool-name">{{ row.name }}</span>
        <ChevronDown class="chevron" :size="14" aria-hidden="true" />
      </summary>
      <div class="tool-detail">
        <div v-if="calls.length > 1 && expanded.has(key)" class="call-picker">
          <button type="button" aria-label="上一次调用" title="上一次调用" :disabled="index === 0" @click="selectCall(calls, index - 1)"><ChevronLeft :size="15" /></button>
          <select aria-label="选择工具调用" :value="index" @change="selectCall(calls, ($event.target as HTMLSelectElement).selectedIndex)">
            <option v-for="(call, i) in calls" :key="call.key" :value="i">第 {{ i + 1 }} 次 · {{ call.title }}{{ call.meta ? ' · ' + call.meta : '' }}</option>
          </select>
          <button type="button" aria-label="下一次调用" title="下一次调用" :disabled="index === calls.length - 1" @click="selectCall(calls, index + 1)"><ChevronRight :size="15" /></button>
        </div>
        <p v-if="row.errorCode" class="error-code">错误码 <code>{{ row.errorCode }}</code></p>
        <template v-if="!row.targetId || !row.id">
          <dl v-if="row.fields.length">
            <template v-for="(field, i) in row.fields" :key="i"><dt>{{ field.label }}</dt><dd>{{ field.value }}</dd></template>
          </dl>
          <p class="hint">此记录未保存可展示的参数或结果详情。仅提供安全摘要。</p>
        </template>
        <AgentToolInspection v-else-if="expanded.has(key)" :key="row.key" :session-id="rootId ?? row.targetId" :target-id="row.targetId"
          :row-id="row.id" :state="row.state" :delivery="deliveryOf(row.delivery)" :duration-ms="countOf(row.durationMs)"
          :fields="row.fields" :tool-name="row.name" />
        <p v-if="row.state === 'running'" class="hint" role="status">工具正在执行，结果会自动更新。</p>
      </div>
    </details>
    <p v-if="!entries.length" class="hint">{{ message.kind === 'exchange' ? '旧工具记录未提供安全摘要，原始协议已隐藏。' : '暂无安全工具摘要。' }}</p>
  </div>
</template>

<style scoped>
.safe-tools { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; container: tools / inline-size; font-size: 12px; font-variant-numeric: tabular-nums; }
details { border: 1px solid var(--qc-hairline); border-radius: 10px; min-width: 0; }
summary { display: flex; align-items: center; min-height: 36px; padding: 6px 12px; gap: 8px; border-radius: 9px; cursor: pointer; list-style: none; }
summary::-webkit-details-marker { display: none; }
summary:hover, .call-picker button:not(:disabled):hover { background: var(--qc-bg-hover); }
summary:focus-visible { outline: 2px solid var(--qc-accent); outline-offset: -2px; }
.state-icon, .chevron { flex: none; }
.summary-title, .tool-name { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.summary-title { font-size: 13px; line-height: 20px; font-weight: 500; }
.summary-meta, .chevron, .hint, dt, [data-state="cancelled"] { color: var(--qc-ink-2); }
.summary-meta { flex: none; }
.tool-name { max-width: 32%; margin-left: auto; font: 12px/1.5 var(--font-mono); color: var(--qc-ink-2); }
.summary-title + .chevron, .summary-meta + .chevron { margin-left: auto; }
details[open] .summary-title { white-space: normal; overflow-wrap: anywhere; }
details:not([open]) .chevron { transform: rotate(-90deg); }
[data-state="ok"] .state-icon { color: var(--qc-success); }
[data-state="error"] :is(.state-icon, .summary-title, .error-code) { color: var(--qc-danger); }
[data-state="running"] .state-icon { color: var(--qc-accent-strong); }
@media (prefers-reduced-motion: no-preference) {
  .chevron { transition: transform 140ms; }
  [data-state="running"] .state-icon { animation: tool-spin 1s linear infinite; }
}
@keyframes tool-spin { to { transform: rotate(360deg); } }
.tool-detail { padding: 0 12px 12px; border-top: 1px solid var(--qc-hairline); }
.call-picker { display: flex; align-items: center; gap: 4px; color: var(--qc-ink-2); margin: 8px 0 0; }
.call-picker button { display: grid; place-items: center; width: 26px; height: 26px; flex: none; border-radius: 6px; }
.call-picker button:disabled { opacity: .35; }
select { min-width: 0; max-width: 100%; padding: 3px; border-radius: 5px; background: var(--qc-bg-side); color: var(--qc-ink); text-overflow: ellipsis; }
dl { display: grid; grid-template-columns: fit-content(40%) minmax(0, 1fr); gap: 4px 12px; margin-top: 8px; }
dt, dd, p { overflow-wrap: anywhere; white-space: pre-wrap; }
p { margin: 8px 0 0; } code { user-select: all; }
@container tools (max-width: 420px) {
  summary { gap: 6px; padding-inline: 8px; }
  .tool-detail { padding-inline: 8px; }
  .tool-name { display: none; }
  .chevron { margin-left: auto; }
}
</style>
