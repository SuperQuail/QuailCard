<script setup lang="ts">
import { computed } from "vue";
import type { AgentCardConfirmation } from "../../domain/agent";
import type { DraftSelection } from "./useAgentDraftSelection";

const props = defineProps<{ decision: AgentCardConfirmation | DraftSelection; busy: boolean }>();
const emit = defineEmits<{ decide: [approved: boolean]; inspect: [] }>();
const primary = computed(() => {
  const item = props.decision;
  if (item.action === "adopt") return item.selected.length ? `采纳 ${item.selected.length} 张` : "采纳所选";
  return item.action === "permanent" ? "永久删除" : "移入回收站";
});
</script>

<template>
  <section class="card-decision mx-auto mb-2 w-full max-w-[760px]" role="group" aria-label="确认卡片操作" :aria-busy="busy">
    <div class="min-w-0 flex-1">
      <div class="decision-heading" aria-live="polite">
        <template v-if="decision.action === 'adopt'">
          <span>将选中的草稿加入题库？</span>
          <button type="button" class="inspect" @click="emit('inspect')">查看草稿</button>
        </template>
        <template v-else>
          <span>{{ decision.action === 'permanent' ? `永久删除 ${decision.count} 张卡片？` : `将 ${decision.count} 张卡片移入回收站？` }}</span>
        </template>
      </div>
      <div class="mt-1 flex min-w-0 gap-2 text-[12px] text-ink-2">
        <span class="truncate" :title="decision.path">{{ decision.path }}</span>
        <span v-if="decision.action === 'adopt'" class="shrink-0">已选 {{ decision.selected.length }} / {{ decision.available.length }}</span>
      </div>
      <template v-if="decision.action !== 'adopt'">
        <p v-if="decision.action === 'permanent'" class="warning">复习记录将一并删除，无法撤销。</p>
        <p v-else class="text-[12px] text-ink-2">卡片和复习记录都可以恢复。</p>
        <p v-if="decision.totalChanges > decision.count" class="warning">本批共 {{ decision.totalChanges }} 项改动，将一起提交。</p>
        <p v-if="decision.titles.length === 1" class="mt-1 truncate text-[12px]" :title="decision.titles[0]">{{ decision.titles[0] }}</p>
        <details v-else-if="decision.titles.length" class="mt-1 text-[12px]">
          <summary class="w-fit cursor-pointer text-ink-2">查看题目{{ decision.count > decision.titles.length ? `（前 ${decision.titles.length} 张）` : '' }}</summary>
          <ol class="soft-scrollbar mt-1 max-h-[min(16vh,112px)] list-decimal space-y-1 overflow-y-auto pl-5">
            <li v-for="(title, index) in decision.titles" :key="index" class="break-words">{{ title }}</li>
          </ol>
        </details>
      </template>
    </div>
    <div class="actions">
      <button type="button" class="ghost-btn" :disabled="busy" @click="emit('decide', false)">{{ decision.action === 'adopt' ? '暂不采纳' : '取消' }}</button>
      <button type="button" class="primary-btn" :class="{ destructive: decision.action !== 'adopt' }"
        :disabled="busy || (decision.action === 'adopt' ? !decision.selected.length : decision.count < 1)" @click="emit('decide', true)">
        {{ busy ? '处理中…' : primary }}
      </button>
    </div>
  </section>
</template>

<style scoped>
.card-decision {
  display: flex; align-items: center; gap: 12px; padding: 12px 14px 12px 18px;
  border: 1px solid var(--qc-hairline); border-radius: 16px; background: var(--qc-bg-paper);
  box-shadow: 0 3px 14px rgb(45 40 31 / 5%);
}
.decision-heading { display: flex; align-items: baseline; flex-wrap: wrap; gap: 2px 12px; font-size: 14px; font-weight: 550; }
.inspect { color: var(--qc-accent-strong); font-size: 12px; font-weight: 500; }
.inspect:hover { text-decoration: underline; }
.actions { flex: none; display: flex; justify-content: flex-end; align-items: center; gap: 6px; }
.actions button { border-radius: 9px; white-space: nowrap; }
.warning { font-size: 12px; color: var(--qc-danger); }
.destructive { background: var(--qc-danger); }
.destructive:hover:not(:disabled) { background: color-mix(in srgb, var(--qc-danger) 88%, black); }
@container agent (max-width: 500px) {
  .card-decision { align-items: stretch; flex-direction: column; gap: 8px; padding: 12px; }
}
</style>
