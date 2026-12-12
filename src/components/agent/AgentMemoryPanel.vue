<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Bookmark, BookOpen, ChevronDown, Pencil, Trash2, X } from "@lucide/vue";
import type { AgentStudyFlow } from "../../composables/useAgentStudy";
import type { LearningRecord, LearningStatus } from "../../domain/agentLearning";
const props = defineProps<{ memory: string; study?: AgentStudyFlow; anchor?: HTMLElement; saveError?: string }>();
const emit = defineEmits<{ save: [text: string]; close: [focus?: boolean]; session: [id: string]; note: [path: string] }>();
const draft = ref(props.memory);
const root = ref<HTMLElement>();
const tab = ref<'memory' | 'learning'>(props.study ? 'learning' : 'memory');
const dirty = computed(() => draft.value !== props.memory || Boolean(editing.value));
const confirming = ref(false);
const submitted = ref<string | null>(null);
/** 只有后端回传保存后的偏好才显示成功，失败时继续保留编辑内容。 */
watch(() => props.memory, (next, previous) => {
  if (draft.value === previous || submitted.value?.trim() === next.trim()) draft.value = next;
  submitted.value = null;
});
/** 点空白区域能收起浮层，未保存的编辑需显式放弃。 */
function dismiss(focus: boolean): void {
  if (dirty.value) { confirming.value = true; return; }
  emit('close', focus);
}
/** 入口按钮的开关事件由父级处理。 */
function outside(event: Event): void {
  if (root.value?.contains(event.target as Node) || props.anchor?.contains(event.target as Node)) return;
  if (dirty.value) { event.preventDefault(); event.stopPropagation(); }
  dismiss(false);
}
/** 输入法的 Escape 留给系统，编辑中的 Escape 先弹出放弃确认。 */
function escape(event: KeyboardEvent): void {
  if (event.key !== 'Escape' || event.isComposing) return;
  event.stopPropagation(); event.preventDefault();
  if (confirming.value) confirming.value = false;
  else dismiss(true);
}
onMounted(() => {
  window.addEventListener('click', outside, true);
  window.addEventListener('keydown', escape, true);
  root.value?.focus({ preventScroll: true });
  if (props.study) void props.study.refresh();
});
onBeforeUnmount(() => {
  window.removeEventListener('click', outside, true);
  window.removeEventListener('keydown', escape, true);
});
defineExpose({ dismiss });
const data = computed(() => props.study?.state.learning);
const busy = computed(() => props.study?.state.updating || props.study?.state.loading);
const pendingDelete = ref('');
const editing = ref<LearningRecord | null>(null);
const expanded = ref('');
const notice = ref('');
watch(dirty, value => { if (!value) confirming.value = false; });
const fields = { covered: '已学习', difficulties: '待巩固', corrections: '纠正', evidence: '依据', nextSteps: '下一步' } as const;
const editableFields = computed(() => editing.value?.kind === 'review' ? { corrections: fields.corrections } : fields);
const statuses: Record<LearningStatus, string> = { exposed: '已接触', learning: '学习中', needsPractice: '待巩固', proficient: '初步掌握', consolidated: '已巩固', unverified: '待验证' };
/** 编辑副本与程序维护的来源、分数分离，取消时不污染欢迎卡。 */
function edit(item: LearningRecord): void {
  editing.value = { ...item };
  pendingDelete.value = '';
}
/** 接收逐行文本，提交前才移除空行。 */
function changeLines(field: keyof typeof fields, event: Event): void {
  if (editing.value) editing.value[field] = (event.target as HTMLTextAreaElement).value.split('\n');
}
/** 保存期间保留表单，失败时可修改重试。 */
async function save(): Promise<void> {
  if (!editing.value || !props.study) return;
  const record = { ...editing.value };
  for (const field of Object.keys(fields) as (keyof typeof fields)[]) record[field] = record[field].map(text => text.trim()).filter(Boolean);
  if (await props.study.update(record)) editing.value = null;
}
/** 明确用户的二次点击后才删除，复习成绩和独立笔记保留。 */
async function remove(id: string): Promise<void> {
  if (pendingDelete.value !== id) { pendingDelete.value = id; return; }
  if (await props.study?.remove(id)) { pendingDelete.value = ''; expanded.value = ''; }
}
/** 摘要可以按需重建，不连带清除学习记录。 */
async function clear(): Promise<void> {
  notice.value = '';
  if (await props.study?.clear()) notice.value = '已清理摘要缓存，原始学习记录保留。';
}
/** 选择记录时再刷新，避免正式复习结束后仍看到之前的统计。 */
function showLearning(): void { tab.value = 'learning'; void props.study?.refresh(); }
</script>
<template>
  <section ref="root" class="memory-panel" tabindex="-1" role="dialog" aria-label="记忆管理">
    <header class="flex items-center gap-2">
      <Bookmark class="text-accent" :size="17" /><h2 class="flex-1 text-[15px] font-medium">学习记忆</h2>
      <button aria-label="关闭记忆管理" class="icon-btn" @click="dismiss(true)"><X :size="16" /></button>
    </header>
    <div v-if="study" class="tabs">
      <button class="tab" :aria-pressed="tab === 'learning'" @click="showLearning">学习记录</button>
      <button class="tab" :aria-pressed="tab === 'memory'" @click="tab = 'memory'">长期偏好</button>
    </div>
    <div v-if="confirming" role="alert" class="flex flex-wrap items-center gap-2 rounded-xl bg-bg-side px-3 py-2">
      <span class="flex-1">有未保存的修改</span><button class="ghost-btn" @click="confirming = false">继续编辑</button>
      <button class="ghost-btn !text-danger" @click="emit('close', true)">放弃修改</button>
    </div>
    <div class="soft-scrollbar min-h-0 space-y-3 overflow-y-auto">
      <template v-if="tab === 'memory'">
        <p class="helper">写下希望 Agent 一直记住的学习目标和偏好。清空后保存即可移除。</p>
        <textarea v-model="draft" class="field-textarea preferences" placeholder="例如，解释生词时先给例句，再讲用法。" aria-label="长期学习记忆" maxlength="8000" @input="submitted = null" />
        <p v-if="saveError && submitted !== null" role="alert" class="text-danger">{{ saveError }}</p>
        <footer class="flex items-center gap-2"><span class="helper flex-1 tabular-nums">{{ draft.length }} / 8000</span>
          <button class="primary-btn" :disabled="draft === memory" @click="submitted = draft; confirming = false; emit('save', draft)">{{ draft === memory && memory ? '已保存' : '保存偏好' }}</button>
        </footer>
      </template>
      <template v-else-if="study">
        <p v-if="study.state.learningError" role="alert" class="text-danger">{{ study.state.learningError }} <button class="underline" @click="study.refresh">重试</button></p>
        <p v-if="!data && busy" role="status" class="helper">正在读取学习记录…</p>
        <template v-if="data">
          <div class="settings">
            <div><span>自动记住学习进度<small>新会话可以接着上次的内容学</small></span>
              <button role="switch" aria-label="自动记住学习进度" :aria-checked="data.enabled" class="toggle-switch" :class="{ 'is-on': data.enabled }" :disabled="busy" @click="study.settings({ enabled: !data.enabled, trackWords: data.trackWords })" />
            </div>
            <div><span>记录查过的单词</span>
              <button role="switch" aria-label="记录查过的单词" :aria-checked="data.trackWords && data.enabled" class="toggle-switch" :class="{ 'is-on': data.trackWords && data.enabled }" :disabled="busy || !data.enabled" @click="study.settings({ enabled: data.enabled, trackWords: !data.trackWords })" />
            </div>
          </div>
          <div class="record-tools"><span>近期记录</span><button v-if="data.records.length" :disabled="busy" title="清理后会从原始记录重新生成摘要" @click="clear">清除摘要缓存</button></div>
          <p v-if="notice" role="status" class="helper">{{ notice }}</p>
          <div v-if="!data.records.length" class="blank"><BookOpen :size="23" :stroke-width="1.5" /><p>还没有学习记录</p><small>{{ data.enabled ? '完成一次复习后，就能在这里回顾进度。' : '开启自动记忆后，这里会显示学习进度。' }}</small></div>
          <section v-for="item in data.records" :key="item.id" class="record rounded-xl border border-hairline bg-bg-paper">
            <button class="record-heading flex w-full items-center gap-2 px-3 py-2.5 text-left" :disabled="!!editing" :aria-expanded="expanded === item.id" @click="expanded = expanded === item.id ? '' : item.id; pendingDelete = ''; editing = null">
              <span class="min-w-0 flex-1 truncate font-medium">{{ item.topic || item.subject || '学习记录' }}</span>
              <span class="text-[12px] text-ink-2">{{ statuses[item.status] }}</span>
              <time class="text-[12px] text-ink-2">{{ new Date(item.updatedAt * 1000).toLocaleDateString('zh-CN') }}</time>
              <ChevronDown :size="14" :class="{ 'rotate-180': expanded === item.id }" />
            </button>
            <div v-if="expanded === item.id" class="space-y-2 border-t border-hairline p-3 leading-6 wrap-anywhere">
              <p v-if="item.reviewResults">记得 {{ item.reviewResults.remembered }} · 困难 {{ item.reviewResults.hard }} · 忘记 {{ item.reviewResults.forgot }}</p>
              <template v-if="editing?.id === item.id">
                <p v-if="editing.kind === 'review'" class="helper">这里只能补充纠正说明。成绩以实际评分为准。</p>
                <div v-else class="grid gap-2">
                  <label>学科<input v-model="editing.subject" class="field-input" /></label><label class="min-w-0">主题<input v-model="editing.topic" class="field-input" /></label>
                  <label>学习状态<select v-model="editing.status" class="field-input"><option v-for="(label, key) in statuses" :key="key" :value="key">{{ label }}</option></select></label>
                </div>
                <label v-for="(label, field) in editableFields" :key="field" class="block">{{ label }}<textarea rows="2" class="field-textarea" :value="editing[field].join('\n')" @input="changeLines(field, $event)" /></label>
                <button class="primary-btn" :disabled="busy || (editing.kind !== 'review' && (!editing.topic.trim() || !editing.subject.trim()))" @click="save">保存纠正</button>
                <button class="ghost-btn" @click="editing = null">取消</button>
              </template>
              <template v-else>
                <template v-for="(label, field) in fields" :key="field"><p v-if="item[field].length"><span class="mr-2 text-ink-2">{{ label }}</span>{{ item[field].join('、') }}</p></template>
                <div class="flex flex-wrap items-center gap-2 text-[12px] text-accent-strong">
                  <button v-if="item.sessionId" class="hover:underline" @click="emit('session', item.sessionId)">来源会话</button>
                  <button v-for="path in item.relatedNotes" :key="path" class="hover:underline" @click="emit('note', path)">{{ path }}</button>
                  <span class="flex-1" />
                  <button class="ghost-btn" :disabled="busy" @click="edit(item)"><Pencil :size="13" />纠正</button>
                  <button class="ghost-btn !text-danger" :disabled="busy" @click="remove(item.id)"><Trash2 :size="13" />{{ pendingDelete === item.id ? '确认删除学习记录' : '删除' }}</button>
                  <button v-if="pendingDelete === item.id" class="ghost-btn" @click="pendingDelete = ''">取消</button>
                </div>
                <p v-if="pendingDelete === item.id" class="text-xs text-ink-2">正式复习成绩和已保存的笔记会保留。</p>
              </template>
            </div>
          </section>
        </template>
      </template>
    </div>
  </section>
</template>
<style scoped>
.memory-panel {
  position: absolute; top: -3px; right: 14px; z-index: 46; display: flex; flex-direction: column; gap: 14px;
  width: min(388px, calc(100% - 28px)); max-height: calc(100% - 12px); padding: 14px 18px 18px;
  border: 1px solid var(--qc-hairline); border-radius: 19px; color: var(--qc-ink); background: var(--qc-bg-paper);
  box-shadow: 0 4px 8px rgb(0 0 0 / 3%), 0 18px 52px rgb(0 0 0 / 12%); outline: none; font-size: 13px;
}
.memory-panel .icon-btn { width: 28px; height: 28px; }
.tabs { display: flex; flex-shrink: 0; gap: 2px; padding: 3px; background: var(--qc-bg-side); border-radius: 11px; }
.tab { flex: 1; font-size: 13px; padding: 6px 8px; border-radius: 8px; color: var(--qc-ink-2); }
.tab[aria-pressed=true] { color: var(--qc-accent-strong); font-weight: 500; background: var(--qc-bg-paper); box-shadow: 0 1px 4px rgb(0 0 0 / 8%); }
.settings > div, .record-tools { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.settings > div { padding-block: 7px; font-size: 14px; line-height: 1.6; }
.settings > div + div { margin-top: 3px; }
.settings button:disabled { opacity: .52; }
.helper, small, .record-tools { display: block; color: var(--qc-ink-2); font-size: 12px; line-height: 1.75; }
.record-tools { display: flex; border-top: 1px solid var(--qc-hairline); padding-top: 13px; }
.record-tools button { font-size: 12px; color: var(--qc-accent-strong); }
.blank { padding: 14px 4px 18px; text-align: center; line-height: 2; }
.blank svg { color: var(--qc-accent); margin: 0 auto 6px; }
.record-heading { font-size: 13px; border-radius: 12px; }
.record-heading:hover { background: var(--qc-bg-hover); }
.field-textarea { min-height: 60px; width: 100%; }
.preferences { resize: vertical; min-height: 138px; max-height: 40vh; background: var(--qc-bg); border-radius: 12px; padding: 12px; font-size: 14px; line-height: 1.7; }
@container agent (max-width: 360px) { .memory-panel { padding: 12px; gap: 10px; right: 7px; width: calc(100% - 14px); } }
</style>
