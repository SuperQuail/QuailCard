<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { ChevronDown, Minimize2, Settings2, X } from "@lucide/vue";
import type { ProviderSummary } from "../../domain/types";
import type { AgentContextUsage } from "../../domain/agentContext";
import { visualViewportSize } from "../../utils/viewport";
const props = defineProps<{
  usage?: AgentContextUsage | null; provider?: ProviderSummary; busy?: boolean; canCompact: boolean;
}>();
const emit = defineEmits<{ compact: []; settings: [] }>();
const button = ref<HTMLButtonElement>();
const panel = ref<HTMLElement>();
const open = ref(false), pinned = ref(false);
const position = ref({ left: "0px", bottom: "0px" });
let delay: ReturnType<typeof setTimeout> | undefined;
/** 切换供应商或模型时保留会话总量的来源，不能拿旧请求除以新窗口。 */
const current = computed(() => props.usage && props.provider?.id === props.usage.providerId && props.provider.model === props.usage.model ? props.usage : null);
const capacity = computed(() => props.provider?.models?.find(m => m.id === props.provider?.model)?.contextWindow ?? current.value?.contextWindow ?? null);
const percent = computed(() => current.value && capacity.value ? current.value.inputTokens * 100 / capacity.value : null);
const percentText = computed(() => {
  const value = percent.value;
  if (value === null) return current.value ? tokens(current.value.inputTokens, current.value.estimated) : '';
  const label = value > 0 && value < 1 ? '<1' : String(Math.floor(value));
  return `${current.value?.estimated ? '≈' : ''}${label}%`;
});
const tone = computed(() => (percent.value ?? 0) >= 90 ? 'var(--qc-danger)' : (percent.value ?? 0) >= 70 ? 'var(--qc-warning)' : 'var(--qc-accent)');
const breakdown = computed(() => current.value && [
  ['系统提示词', current.value.systemTokens], ['对话历史', current.value.historyTokens],
  ['工具及资料', current.value.toolTokens], ['学习记忆', current.value.memoryTokens],
] as const);
/** 未报告的缓存与真实零命中必须能区分。 */
function tokens(value?: number | null, approximate = false): string {
  if (value == null) return '暂无数据';
  return (approximate ? '≈' : '') + value.toLocaleString('zh-CN');
}
/** 浮层挂到 body，避开输入框和欢迎页滚动容器的裁剪。 */
function place(): void {
  const rect = button.value?.getBoundingClientRect();
  if (!rect) return;
  const view = visualViewportSize();
  const maxLeft = view.width - (panel.value?.offsetWidth || 310) - 10;
  const bottom = Math.max(10, Math.min(view.height - rect.top + 6, view.height - (panel.value?.offsetHeight || 330) - 10));
  position.value = { left: `${Math.max(10, Math.min(rect.left, maxLeft))}px`, bottom: `${bottom}px` };
}
/** 悬停可临时查看，点击固定后允许键盘移入详情。 */
function show(): void { clearTimeout(delay); open.value = true; void nextTick(place); }
/** 延迟收起允许指针跨过按钮和面板之间的留白。 */
function leave(): void { clearTimeout(delay); if (!pinned.value) delay = setTimeout(close, 220); }
/** 清理固定状态和排队中的收起操作。 */
function close(): void { clearTimeout(delay); pinned.value = false; open.value = false; }
/** 点击外部不吞掉后续原始按钮事件。 */
function outside(event: Event): void {
  if (!panel.value?.contains(event.target as Node) && !button.value?.contains(event.target as Node)) close();
}
/** Esc 只处理最上层浮窗。 */
function escape(event: KeyboardEvent): void {
  if (event.key !== 'Escape' || event.isComposing) return;
  const keyboard = pinned.value;
  close();
  if (keyboard) { event.stopPropagation(); event.preventDefault(); button.value?.focus(); }
}
/** 只在浮窗打开时挂全局事件。 */
function detach(): void {
  window.removeEventListener('resize', place);
  window.removeEventListener('scroll', place, true);
  window.removeEventListener('pointerdown', outside, true);
  window.removeEventListener('keydown', escape, true);
}
/** 用键盘固定时把焦点移到浮窗，Tab 可直接操作内部按钮。 */
function toggle(keyboard: boolean): void {
  if (pinned.value) { close(); return; }
  pinned.value = true;
  show();
  if (keyboard) void nextTick(() => panel.value?.focus({ preventScroll: true }));
}
watch(current, () => { if (open.value) void nextTick(place); });
watch(open, value => {
  if (!value) { detach(); return; }
  window.addEventListener('resize', place);
  window.addEventListener('scroll', place, true);
  window.addEventListener('pointerdown', outside, true);
  window.addEventListener('keydown', escape, true);
});
onBeforeUnmount(() => { clearTimeout(delay); detach(); });
</script>
<template>
  <button ref="button" class="gauge" type="button" :aria-expanded="open" aria-haspopup="dialog" aria-label="上下文窗口" :aria-description="current ? percentText : '首次请求后显示用量'" :style="{ '--ring-ink': tone }"
    @mouseenter="show" @mouseleave="leave" @click="toggle($event.detail === 0)" @keydown.down.prevent="toggle(true)">
    <svg aria-hidden="true" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8">
      <circle cx="9" cy="9" r="7.25" :opacity="percent === null ? .48 : .24" />
      <circle v-if="percent !== null && percent > 0" cx="9" cy="9" r="7.25" pathLength="100"
        transform="rotate(-90 9 9)" :stroke-dasharray="`${Math.min(percent, 100)} 100`" />
    </svg>
    <span v-if="current" class="value">{{ percentText }}</span>
    <ChevronDown :size="12" :stroke-width="2" aria-hidden="true" class="caret" />
  </button>
  <Teleport to="body">
    <section v-if="open" ref="panel" class="usage soft-scrollbar" :style="position" tabindex="-1" role="dialog" aria-label="上下文用量详情" @mouseenter="show" @mouseleave="leave">
      <header class="flex items-center justify-between"><strong class="text-[14px] text-ink">上下文窗口</strong><button class="icon-btn" aria-label="关闭用量详情" @click="close(); button?.focus()"><X :size="14" /></button></header>
      <div v-if="current || capacity" class="summary">
        <span>{{ current ? tokens(current.inputTokens, current.estimated) : '待首次请求' }} / {{ capacity ? tokens(capacity) : '上限未知' }} Token</span>
        <strong v-if="percent !== null" :style="{ color: tone }">{{ percent.toFixed(1) }}%</strong>
      </div>
      <div v-if="percent !== null" class="meter"><div :style="{ width: Math.min(100, percent) + '%', backgroundColor: tone }" /></div>
      <template v-if="current">
        <p class="mb-2 text-[11px] text-ink-3">{{ current.estimated ? '本地估算' : '最近请求的输入量' }} · 各项为估算值</p>
        <dl><div v-for="[label, count] in breakdown" :key="label"><dt>{{ label }}</dt><dd>{{ tokens(count, true) }}</dd></div>
          <div v-if="capacity"><dt>剩余窗口</dt><dd>{{ tokens(Math.max(0, capacity - current.inputTokens), current.estimated) }}</dd></div>
          <div><dt>预留输出</dt><dd>{{ tokens(current.reservedOutputTokens) }}</dd></div>
        </dl>
        <dl class="mt-2 border-t border-hairline pt-2">
          <div><dt>本次缓存命中</dt><dd>{{ tokens(current.cacheReadTokens) }}</dd></div>
          <div><dt>本次缓存写入</dt><dd>{{ tokens(current.cacheWriteTokens) }}</dd></div>
          <div><dt>累计输入 / 输出</dt><dd>{{ tokens(current.totalInputTokens, current.totalEstimated) }} / {{ tokens(current.totalOutputTokens, current.totalEstimated) }}</dd></div>
          <div v-if="current.compression"><dt>最近压缩</dt><dd>{{ tokens(current.compression.beforeTokens, true) }} → {{ tokens(current.compression.afterTokens, true) }}</dd></div>
        </dl>
      </template>
      <p v-else class="my-2 leading-5">{{ usage ? '模型已切换，下一次请求后更新统计。' : '首次请求后显示用量和缓存命中。' }}</p>
      <div v-if="current || canCompact || !capacity" class="mt-3 flex flex-wrap gap-2 border-t border-hairline pt-2">
        <button v-if="current || canCompact" type="button" class="ghost-btn" :disabled="!canCompact || busy" @click="close(); emit('compact')"><Minimize2 :size="14" />{{ busy ? '正在压缩…' : '压缩上下文' }}</button>
        <button v-if="!capacity" type="button" class="ghost-btn" @click="close(); emit('settings')"><Settings2 :size="14" />模型设置</button>
      </div>
    </section>
  </Teleport>
</template>
<style scoped>
.gauge { display: inline-flex; flex-shrink: 0; align-items: center; gap: 6px; height: 31px; padding: 0 8px; font-size: 13px; white-space: nowrap; border-radius: 10px; color: var(--qc-ink-2); font-variant-numeric: tabular-nums; }
.gauge:hover, .gauge[aria-expanded=true] { background: var(--qc-bg-hover); color: var(--qc-ink); }
.usage { position: fixed; z-index: 75; width: min(310px, calc(100vw - 20px)); max-height: calc(var(--qc-vv-height, 100dvh) - 20px); overflow-y: auto; padding: 12px 16px; border: 1px solid var(--qc-hairline); border-radius: 16px; background: var(--qc-bg-paper); box-shadow: 0 6px 28px rgb(0 0 0 / 12%); color: var(--qc-ink-2); font-size: 12px; font-variant-numeric: tabular-nums; }
.usage dl > div { display: flex; justify-content: space-between; gap: 8px; line-height: 23px; }
.usage dd { color: var(--qc-ink); }
.gauge svg:first-child, .value { color: var(--ring-ink); }
.gauge[aria-expanded=true] .caret { transform: rotate(180deg); }
.usage:focus { outline: none; }
.summary { display: flex; align-items: center; justify-content: space-between; gap: 6px; color: var(--qc-ink); padding-block: 4px; font-size: 13px; }
.meter { height: 6px; margin: 7px 0 12px; border-radius: 3px; background: var(--qc-bg-active); overflow: hidden; }
.meter div { height: 100%; border-radius: inherit; }
.usage .ghost-btn { font-size: 12px; padding-inline: 7px; }
.usage .ghost-btn:disabled { opacity: .55; }
@container agent (max-width: 400px) {
  .gauge { gap: 4px; font-size: 12px; padding-inline: 5px; }
}
@container agent (max-width: 295px) { .caret { display: none; } }
</style>
