<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { History, Plus, X, Bookmark, ArrowDown, NotebookPen, LoaderCircle, BookOpen, Layers, FolderOpen } from "@lucide/vue";
import { projectAgentAutonomy, projectAgentAutonomyRun } from "../../domain/agentAutonomy";
import type { AgentChildDetailState, AgentChildInfo, AgentImage, AgentMessage, AgentRun, AgentSession } from "../../domain/agent";
import AgentImages from "./AgentImages.vue";
import AgentVideo from "./AgentVideo.vue";
import type { AppendWordGroupResult, NoteSummary, ProviderSummary } from "../../domain/types";
import type { ReviewSessionFlow } from "../../services/reviewSession";
import AgentAction from "./AgentAction.vue";
import AgentText from "./AgentText.vue";
import AgentReview from "./AgentReview.vue";
import AgentDrafts from "./AgentDrafts.vue";
import AgentComposer from "./AgentComposer.vue";
import AgentMemoryPanel from "./AgentMemoryPanel.vue";
import AgentContextGauge from "./AgentContextGauge.vue";
import AgentBookMark from "./AgentBookMark.vue";
import AgentRecentStudy from "./AgentRecentStudy.vue";
import AgentSelection from "./AgentSelection.vue";
import AgentCopyReply from "./AgentCopyReply.vue";
import { useTranscriptScroll } from "./useTranscriptScroll";
import type { AgentStudyFlow } from "../../composables/useAgentStudy";
import AgentHistory from "./AgentHistory.vue";
import AgentReasoning from "./AgentReasoning.vue";
import AgentSafeToolCalls from "./AgentSafeToolCalls.vue";
import AgentChildDetail from "./AgentChildDetail.vue";
import AgentPlan from "./AgentPlan.vue";
import AgentHeaderChips from "./AgentHeaderChips.vue";
import AgentAutonomyNotice from "./AgentAutonomyNotice.vue";
import VirtualScrollbar from "../VirtualScrollbar.vue";
const props = defineProps<{
  session: AgentSession | null; sessions: AgentSession[]; run: AgentRun | null; draft: string;
  selectedPaths: string[]; providerId: string; providers: ProviderSummary[]; notes: NoteSummary[];
  memory: string; error: string; loading: boolean; sending: boolean; aiGrading: boolean;
  suspended?: boolean; study?: AgentStudyFlow; wordGroups?: Array<{ path: string; title: string }>;
  children?: AgentChildInfo[]; childrenError?: string;
  childDetail?: AgentChildDetailState | null;
  images?: AgentImage[]; readingImages?: boolean;
  reviewFlow: (message: AgentMessage) => ReviewSessionFlow;
}>();
const emit = defineEmits<{
  send: [text: string]; stop: []; newSession: []; session: [id: string]; close: []; settings: [];
  draft: [text: string]; scope: [paths: string[]]; deleteSession: [id: string]; action: [name: string, value: string];
  memory: [content: string]; collected: [result: AppendWordGroupResult];
  pasteImages: [files: File[]]; removeImage: [index: number];
  adopt: [messageId: string, ids: string[]];
  openChild: [id: string]; closeChild: []; refreshChild: [];
  refreshChildren: []; interruptChild: [id: string];
  messageChild: [id: string, message: string]; resumeGoal: [];
}>();
const historyOpen = ref(false), memoryOpen = ref(false);
const memoryButton = ref<HTMLButtonElement>();
const memoryPanel = ref<InstanceType<typeof AgentMemoryPanel>>();
/** 两个资料面板互斥，键盘退出后焦点回到入口。 */
function toggleMemory(): void {
  historyOpen.value = false;
  if (memoryOpen.value) memoryPanel.value?.dismiss(true);
  else memoryOpen.value = true;
}
/** 仅键盘关闭时恢复焦点，点击正文时不抢光标。 */
function dismissMemory(restore = false): void {
  memoryOpen.value = false;
  if (restore) memoryButton.value?.focus();
}
const scroll = ref<HTMLElement | null>(null), outerScroll = ref<HTMLElement | null>(null), selectedReview = ref("");
/** 丢弃其他会话的运行快照，避免旧任务误锁当前输入与目标操作。 */
const savedAutonomy = computed(() => projectAgentAutonomy(props.session, null));
/** 实时状态只叠加运行字段，静态目标与计划不因每个 token 重新复制。 */
const autonomy = computed(() => projectAgentAutonomyRun(savedAutonomy.value, props.session?.id, props.run));
const running = computed(() => autonomy.value.busy || props.sending);
/** 实时思考行只在推理还没落盘时显示，落盘后由历史消息接管，避免重复。 */
const showReasoning = computed(() => {
  const run = props.run;
  if (!run?.reasoning || run.sessionId !== props.session?.id) return false;
  return !props.session?.messages.some(message => message.kind === "reasoning" && message.id === run.reasoningMessageId);
});
const ready = computed(() => props.providers.some(p => p.id === props.providerId && (p.hasCredential || p.hasApiKey)));
const provider = computed(() => props.providers.find(p => p.id === props.providerId));
const studyBusy = computed(() => !!props.study && (props.study.state.phase !== 'idle' || props.study.state.compacting));
const blocked = computed(() => props.loading || running.value || studyBusy.value);
const { follow, selecting, trackScroll, followOutput, jumpToEnd } = useTranscriptScroll(scroll, () => props.session?.id, () => Boolean(props.childDetail || props.suspended || memoryOpen.value));
const baseline = ref(new Set<string>());
/** 一轮开始时记住历史身份，仅本轮新答案逐字显示，重新打开历史直接展示。 */
watch([() => props.session?.id, () => props.run?.id], () => {
  baseline.value = new Set(props.session?.messages.map(message => message.id) ?? []);
}, { immediate: true, flush: "sync" });
/** 当前计划在头部呈现；旧会话仅显示最后一条历史计划，避免整屏旧清单。 */
const visible = computed(() => {
  const all = props.session?.messages ?? [];
  const lastPlan = [...all].reverse().find(message => message.kind === "plan")?.id;
  const messages = all.filter(m => m.kind !== "running" && !(m.kind === "interrupted" && running.value)
    && (m.kind !== "plan" || (!props.session?.plan && m.id === lastPlan)));
  const run = props.run;
  const streamed = run?.text && run.sessionId === props.session?.id && !messages.some(message => run.textMessageId ? message.id === run.textMessageId : message.content === run.text)
    ? { id: run.textMessageId || `${run.id}-stream`, role: "assistant", kind: "text", content: run.text, data: null }
    : null;
  // 实时思考必须排在流式正文之前，和落盘后的历史顺序一致。
  const liveReasoning = run && showReasoning.value
    ? { id: run.reasoningMessageId || `${run.id}-reasoning`, role: "assistant", kind: "reasoning", content: run.reasoning, data: { live: true } }
    : null;
  return [...messages, ...(liveReasoning ? [liveReasoning] : []), ...(streamed ? [streamed] : [])];
});
/** 已停止的回答立即显示剩余文字，正常完成则播放完已收到的队列。 */
function animateMessage(message: AgentMessage): boolean {
  return message.role === "assistant" && message.kind === "text" && !!props.run && !["cancelled", "failed"].includes(props.run.state) && !baseline.value.has(message.id);
}
/** 历史附件只接受受支持的数据图片，不把任意消息字段作为外部链接加载。 */
function messageImages(message: AgentMessage): AgentImage[] {
  const images = message.data?.images;
  return Array.isArray(images) ? images.filter((image): image is AgentImage => !!image && typeof image.name === "string" && typeof image.dataBase64 === "string" && ["image/png", "image/jpeg", "image/webp"].includes(image.mimeType)) : [];
}
const reviews = computed(() => visible.value.filter(m => m.kind === "review"));
const activeReview = computed(() => selectedReview.value || reviews.value[reviews.value.length - 1]?.id);
const empty = computed(() => !visible.value.length && !running.value);
const recent = computed(() => props.study?.state.learning?.enabled ? props.study.state.learning.recentTopics : []);
const suggestions = [
  { icon: BookOpen, label: "带我学习", text: "带我学习这些笔记，先了解我的目标" },
  { icon: Layers, label: "今日复习", text: "开始今日复习" },
  { icon: FolderOpen, label: "整理知识库", text: "帮我整理笔记，先看看有哪些资料" },
];
/** 工具消息统一映射注册组件，正文与交互块各自承担展示职责。 */
const renderers: Record<string, typeof AgentAction> = { note: AgentAction, change: AgentAction, card: AgentAction, generate: AgentAction, memory: AgentAction, video: AgentVideo };
/** 追问内容追加到已有草稿，不清空用户编辑中的文字。 */
function askAbout(text: string): void {
  emit('draft', [props.draft, text].filter(Boolean).join('\n\n'));
  void nextTick(() => composer.value?.querySelector('textarea')?.focus());
}
const composer = ref<HTMLElement | null>(null);
/** 只在成功收录时登记目标单词组，资料刷新走笔记页的统一处理。 */
function collected(result: AppendWordGroupResult): void {
  emit('collected', result);
  if (result.added) void props.study?.lookup('', result.path);
}
/** 窄窗口选择历史后收起抽屉，立即显示所选对话。 */
function selectHistory(id: string): void {
  dismissMemory();
  emit("session", id);
  if (window.innerWidth < 768) historyOpen.value = false;
}
watch([() => props.run?.sequence, () => visible.value.length], followOutput, { flush: 'post' });
watch(() => props.session?.id, () => { selectedReview.value = ''; memoryOpen.value = false; });
</script>
<template>
  <section class="agent-workspace relative flex h-full min-h-0 min-w-0 flex-1 flex-col bg-bg" aria-label="学习 Agent 工作区">
    <header class="workspace-head flex min-h-14 shrink-0 flex-wrap items-center px-3 py-1.5 sm:px-5">
      <span class="shrink-0 text-[15px] font-medium">学习 Agent</span>
      <span class="session-title min-w-0 flex-1 truncate text-[12px] text-ink-2"><template v-if="session?.title && !empty">{{ session.title }}</template></span>
      <AgentHeaderChips class="shrink-0" :goal="autonomy.goal" :goal-phase="autonomy.goalPhase" :run-state="autonomy.runState"
        :waiting-reason="autonomy.waitingReason" :current-phase="run?.sessionId === session?.id ? run?.phase : undefined"
        :busy="running" :disabled="loading" :can-resume="ready && !sending && !readingImages"
        :children="children ?? []" :root-id="session?.id" :children-error="childrenError"
        @stop="emit('stop')" @resume-goal="emit('resumeGoal')" @refresh-children="emit('refreshChildren')"
        @open-child="emit('openChild', $event)" @interrupt-child="emit('interruptChild', $event)" @message-child="(id: string, message: string) => emit('messageChild', id, message)" />
      <button ref="memoryButton" class="memory-trigger" type="button" aria-haspopup="dialog" :aria-expanded="memoryOpen" aria-label="学习记忆" title="学习记录和长期偏好" @click="toggleMemory">
        <Bookmark :size="15" :stroke-width="1.85" aria-hidden="true" />记忆
      </button>
      <span class="head-divider" aria-hidden="true" />
      <button class="icon-btn" title="会话历史" aria-label="会话历史" :aria-expanded="historyOpen" @click="dismissMemory(); historyOpen = !historyOpen"><History :size="17" /></button>
      <button class="icon-btn" title="新建会话" aria-label="新建会话" :disabled="blocked" @click="emit('newSession')"><Plus :size="18" /></button>
      <button class="icon-btn" title="返回笔记" aria-label="返回笔记" @click="emit('close')"><X :size="18" /></button>
    </header>
    <div class="relative flex min-h-0 flex-1">
    <div class="flex min-h-0 min-w-0 flex-1 flex-col">
    <AgentMemoryPanel v-if="memoryOpen" ref="memoryPanel" :save-error="error" :memory="memory" :study="study" :anchor="memoryButton" @close="dismissMemory"
      @save="emit('memory', $event)" @session="selectHistory" @note="emit('action', 'note', $event)" />
    <div ref="outerScroll" class="flex min-h-0 flex-1 flex-col" :class="{ 'welcome overflow-y-auto soft-scrollbar': empty }">
    <div ref="scroll" class="soft-scrollbar min-h-0" :class="empty ? 'intro shrink-0' : 'flex-1 overflow-y-auto'" @scroll="trackScroll">
      <div class="mx-auto w-full max-w-[792px] space-y-8 px-4" :class="{ 'py-7': !empty }">
        <!-- 当前计划是正文第一行折叠卡；历史 plan 消息在 visible 里被过滤，避免重复。 -->
        <AgentPlan v-if="autonomy.plan.steps.length" :plan="autonomy.plan" :evidence="autonomy.goal?.evidence" :criteria="autonomy.goal?.acceptanceCriteria" @open-child="emit('openChild', $event)" />
        <div v-if="empty" class="text-center">
          <AgentBookMark v-if="!recent.length" />
          <h1 class="welcome-title">{{ recent.length ? '接着上次学？' : '今天想学点什么？' }}</h1>
          <AgentRecentStudy v-if="recent.length" :topics="recent" :disabled="blocked || !ready || !!readingImages"
            @send="emit('send', $event)" @note="emit('action', 'note', $event)" />
        </div>
        <article v-for="message in visible" :key="message.id" class="min-w-0" :aria-label="['agent_message', 'goal_round'].includes(message.kind) ? '任务状态' : message.role === 'user' ? '你' : '学习 Agent'" :class="message.role === 'user' && message.kind !== 'agent_message' ? 'ml-auto w-fit max-w-[80%] rounded-[22px] bg-bg-side px-5 py-3' : 'w-full'">
          <AgentImages v-if="message.role === 'user'" :images="messageImages(message)" />
          <template v-if="message.kind === 'review'">
            <AgentReview v-if="message.id === activeReview && !running && !suspended" :flow="reviewFlow(message)" :ai-grading="aiGrading"
              :study-enabled="!!study && ready" :study-busy="blocked" @study="study?.generate()"
              @summary="emit('send', $event)" @generate="emit('send', '请帮助我从允许范围内的笔记生成学习卡片')" />
            <button v-else class="ghost-btn border border-hairline" :disabled="running" @click="selectedReview = message.id">{{ running ? '正在准备复习…' : '打开这轮复习' }}</button>
          </template>
          <AgentDrafts v-else-if="message.kind === 'drafts'" :message="message" :disabled="running" @adopt="(id, ids) => emit('adopt', id, ids)" />
          <AgentReasoning v-else-if="message.kind === 'reasoning'" :text="message.content" :running="running && message.data?.live === true" />
          <AgentSafeToolCalls v-else-if="['tool_calls', 'exchange'].includes(message.kind)" :message="message" />
          <AgentPlan v-else-if="message.kind === 'plan'" :message="message" :evidence="autonomy.goal?.evidence" :criteria="autonomy.goal?.acceptanceCriteria" @open-child="emit('openChild', $event)" />
          <AgentAutonomyNotice v-else-if="['agent_message', 'goal_round'].includes(message.kind)" :message="message" />
          <component :is="renderers[message.kind]" v-else-if="renderers[message.kind]" :message="message" :disabled="running" @action="(name: string, value: string) => emit('action', name, value)" />
          <template v-else>
            <div :data-agent-reply="message.role === 'assistant' && message.kind === 'text' ? message.id : undefined">
              <AgentText :text="message.content" :animate="animateMessage(message)" @progress="followOutput" @note="emit('action', 'note', $event)" />
            </div>
            <AgentCopyReply v-if="message.role === 'assistant' && message.kind === 'text' && message.content" :text="message.content" />
          </template>
        </article>
        <div v-if="running" class="space-y-3" role="status">
          <p class="flex items-center gap-2 text-[13px] text-ink-2"><span class="size-2 shrink-0 animate-pulse rounded-full bg-accent" />{{ run?.phase ?? '正在开始…' }}</p>
        </div>
      </div>
    </div>
    <AgentSelection v-if="study && !suspended && !childDetail && !memoryOpen" :container="scroll" :word-groups="wordGroups ?? []"
      :translate="study.translate" :session-id="session?.id" @active="selecting = $event" @ask="askAbout" @added="collected" @lookup="word => study?.lookup(word)" />
    <footer ref="composer" class="composer-area relative shrink-0 px-4 pb-4 pt-2">
      <button v-if="!follow && !empty && !selecting" class="absolute bottom-full left-1/2 z-10 flex -translate-x-1/2 items-center gap-1 rounded-full border border-hairline bg-bg-paper px-3 py-1.5 text-xs text-ink-2 shadow-sm hover:text-ink" @click="jumpToEnd"><ArrowDown :size="14" />回到底部</button>
      <div v-if="study?.state.error || study?.state.result" class="mx-auto mb-2 flex max-w-[760px] flex-wrap items-center gap-2 rounded-xl bg-bg-side px-3 py-2 text-[13px]" role="status">
        <span v-if="study.state.error" class="flex-1 text-danger">{{ study.state.error }}</span>
        <template v-else-if="study.state.result">
          <span class="min-w-0 flex-1 truncate" :title="study.state.result.path">{{ study.state.result.unchanged ? '没有新增内容' : '已保存' }} · {{ study.state.result.path }}</span>
          <button class="text-accent-strong hover:underline" :disabled="studyBusy" @click="emit('action', 'note', study.state.result.path)">打开笔记</button>
          <button v-if="study.state.result.changeId" class="text-ink-2 hover:underline" :disabled="blocked" @click="study.undo">撤销</button>
        </template>
        <button class="rounded-md p-1 hover:bg-bg-hover" aria-label="关闭笔记提示" @click="study.state.error = ''; study.state.result = null"><X :size="14" /></button>
      </div>
      <AgentComposer :key="session?.id" class="mx-auto w-full max-w-[760px]" :draft="draft" :selected-paths="selectedPaths" :notes="notes" :ready="ready" :running="running" :loading="loading || studyBusy" :error="error"
        :images="images" :reading-images="readingImages" @paste-images="emit('pasteImages', $event)" @remove-image="emit('removeImage', $event)"
        @send="emit('send', $event)" @stop="emit('stop')" @draft="emit('draft', $event)" @scope="emit('scope', $event)" @settings="emit('settings')">
        <template #context>
          <AgentContextGauge :usage="session?.contextUsage" :provider="provider" :can-compact="!!study && !empty && ready && !blocked" :busy="study?.state.compacting"
            @compact="study?.compact()" @settings="emit('settings')" />
        </template>
        <template #study>
          <button v-if="study" type="button" class="study-button" :data-phase="study.state.phase"
            :title="study.state.phase === 'preparing' ? '取消生成' : empty ? '有对话或复习记录后即可整理' : '将本次学习整理成 Markdown 笔记'"
            :disabled="study.state.phase !== 'preparing' && (blocked || !ready || empty)" @click="study.state.phase === 'preparing' ? study.cancel() : study.generate()">
            <LoaderCircle v-if="study.state.phase !== 'idle'" class="animate-spin" :size="15" /><NotebookPen v-else :size="15" :stroke-width="1.8" />
            {{ study.state.phase === 'preparing' ? '取消整理' : study.state.phase === 'saving' ? '保存中…' : study.state.phase === 'undoing' ? '撤销中…' : '学习笔记' }}
          </button>
        </template>
      </AgentComposer>
      <nav v-if="empty" aria-label="快捷学习" class="quick-actions">
        <button v-for="suggestion in suggestions" :key="suggestion.text" :disabled="!ready || blocked || !!readingImages" @click="emit('send', suggestion.text)">
          <component :is="suggestion.icon" :size="15" :stroke-width="1.8" aria-hidden="true" />{{ suggestion.label }}
        </button>
      </nav>
    </footer>
    </div>
    </div>
    <AgentChildDetail v-if="childDetail" v-bind="childDetail" :root-id="session?.id ?? ''" :children="children ?? []" :disabled="loading" :management-error="childrenError"
      @open-child="emit('openChild', $event)" @close-child="emit('closeChild')" @refresh-child="emit('refreshChild')"
      @interrupt-child="emit('interruptChild', $event)" @message-child="(id: string, message: string) => emit('messageChild', id, message)" />
    <AgentHistory v-if="historyOpen" :sessions="sessions" :active-id="session?.id" :busy="blocked" @select="selectHistory" @delete="emit('deleteSession', $event)" @close="historyOpen = false" />
    <VirtualScrollbar :target="empty ? outerScroll : scroll" />
    </div>
  </section>
</template>

<style scoped>
.agent-workspace :deep(.icon-btn) { width: 36px; height: 36px; border-radius: 50%; }
.agent-workspace :deep(button:disabled) { cursor: default; }
header .icon-btn:disabled { opacity: 0.35; }
.agent-workspace { container: agent / inline-size; }
.workspace-head { gap: 2px; }
.session-title:not(:empty) { margin-left: 12px; padding-left: 12px; border-left: 1px solid var(--qc-hairline); }
.memory-trigger, .study-button, .quick-actions button {
  display: inline-flex; align-items: center; justify-content: center; gap: 6px;
  font-size: 13px; line-height: 1.3; color: var(--qc-ink-2); white-space: nowrap;
  transition: background-color 120ms, color 120ms;
}
.memory-trigger { padding: 7px 10px; border-radius: 9px; }
.head-divider { margin: 0 5px; height: 15px; border-left: 1px solid var(--qc-hairline); }
.memory-trigger:hover, .quick-actions button:not(:disabled):hover { background: var(--qc-bg-hover); color: var(--qc-ink); }
.memory-trigger[aria-expanded=true] { background: var(--qc-accent-soft); color: var(--qc-accent-strong); }
.memory-trigger[aria-expanded=true] svg { fill: var(--qc-accent); stroke: var(--qc-accent); }
.welcome::before, .welcome::after { content: ''; min-height: 16px; flex: 2 0 0; }
.welcome::after { flex-grow: 3; }
.welcome-title { margin: 0; font-size: clamp(22px, 4.8cqw, 28px); line-height: 1.4; font-weight: 550; letter-spacing: -.035em; }
.welcome .composer-area { padding-top: 26px; width: min(100%, 712px); margin-inline: auto; }
.study-button { border-radius: 9px; padding: 7px 10px; background: var(--qc-accent-soft); color: var(--qc-accent-strong); }
.study-button:disabled { background: var(--qc-bg-hover); color: color-mix(in srgb, var(--qc-ink-2) 78%, var(--qc-ink-3)); }
.study-button:not(:disabled):hover { background: color-mix(in srgb, var(--qc-accent) 19%, transparent); }
.study-button[data-phase=preparing] { background: var(--qc-bg-hover); color: var(--qc-ink-2); }
.quick-actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; margin-top: 14px; gap: 3px clamp(0px, 1.5cqw, 14px); }
.quick-actions button { padding: 8px 10px; border-radius: 10px; }
.quick-actions button svg { color: var(--qc-accent); }
.quick-actions button:disabled { opacity: .55; }
@container agent (max-width: 400px) {
  .workspace-head { gap: 0; padding-inline: 10px 6px; }
  .workspace-head .icon-btn { width: 31px; }
  .session-title:not(:empty) { margin: 0; border: none; padding: 0; font-size: 0; }
  .memory-trigger, .study-button { padding-inline: 7px; font-size: 12px; gap: 4px; }
  .head-divider { margin: 0 1px; }
  .composer-area { padding-inline: 10px; }
  .quick-actions { column-gap: 1px; }
  .quick-actions button { font-size: 12px; padding-inline: 6px; gap: 4px; }
}
@container agent (max-width: 295px) {
  .quick-actions svg, .memory-trigger svg { display: none; }
  .quick-actions button { padding-inline: 4px; }
  .study-button { padding-inline: 6px; }
}
</style>
