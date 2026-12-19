<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { History, Plus, X, Bookmark, ArrowDown, NotebookPen, LoaderCircle, BookOpen, Layers, FolderOpen, AtSign } from "@lucide/vue";
import { projectAgentAutonomy, projectAgentAutonomyRun } from "../../domain/agentAutonomy";
import type { AgentChildDetailState, AgentChildInfo, AgentImage, AgentMessage, AgentMessageQuote, AgentRun, AgentSession } from "../../domain/agent";
import AgentImages from "./AgentImages.vue";
import AgentVideo from "./AgentVideo.vue";
import type { AppendWordGroupResult, NoteSummary, ProviderSummary } from "../../domain/types";
import type { ReviewSessionFlow } from "../../services/reviewSession";
import AgentAction from "./AgentAction.vue";
import AgentText from "./AgentText.vue";
import AgentStudyDetails from "./AgentStudyDetails.vue";
import { hasStudyContent, studyStages } from "../../domain/agentStudy";
import AgentReview from "./AgentReview.vue";
import AgentDrafts from "./AgentDrafts.vue";
import AgentCardDecision from "./AgentCardDecision.vue";
import { useAgentDraftSelection } from "./useAgentDraftSelection";
import AgentComposer from "./AgentComposer.vue";
import AgentMemoryPanel from "./AgentMemoryPanel.vue";
import AgentContextGauge from "./AgentContextGauge.vue";
import AgentBookMark from "./AgentBookMark.vue";
import AgentRecentStudy from "./AgentRecentStudy.vue";
import AgentSelection from "./AgentSelection.vue";
import AgentMessageActions from "./AgentMessageActions.vue";
import { messageQuoteExcerpt } from "../../markdown/plainText";
import { useTranscriptScroll } from "./useTranscriptScroll";
import type { AgentStudyFlow } from "../../composables/useAgentStudy";
import AgentHistory from "./AgentHistory.vue";
import AgentReasoning from "./AgentReasoning.vue";
import AgentSafeToolCalls from "./AgentSafeToolCalls.vue";
import { toolTimeline } from "../../domain/agentToolHistory";
import AgentChildDetail from "./AgentChildDetail.vue";
import AgentPlan from "./AgentPlan.vue";
import AgentHeaderChips from "./AgentHeaderChips.vue";
import AgentAutonomyNotice from "./AgentAutonomyNotice.vue";
import VirtualScrollbar from "../VirtualScrollbar.vue";
const props = defineProps<{
  session: AgentSession | null; sessions: AgentSession[]; run: AgentRun | null; draft: string;
  selectedPaths: string[]; quotedMessage?: AgentMessageQuote | null; providerId: string; providers: ProviderSummary[]; notes: NoteSummary[];
  memory: string; error: string; loading: boolean; sending: boolean; aiGrading: boolean;
  answeringCardOperation?: string | null;
  suspended?: boolean; study?: AgentStudyFlow; wordGroups?: Array<{ path: string; title: string }>;
  children?: AgentChildInfo[]; childrenError?: string;
  childDetail?: AgentChildDetailState | null;
  images?: AgentImage[]; readingImages?: boolean;
  reviewFlow: (message: AgentMessage) => ReviewSessionFlow;
}>();
const emit = defineEmits<{
  send: [text: string]; regenerate: [messageId: string]; stop: []; newSession: []; session: [id: string]; close: []; settings: [];
  draft: [text: string]; scope: [paths: string[]]; deleteSession: [id: string]; action: [name: string, value: string];
  clearQuote: []; quote: [quote: AgentMessageQuote]; branch: [messageId: string]; deleteMessage: [messageId: string];
  memory: [content: string]; collected: [result: AppendWordGroupResult];
  pasteImages: [files: File[]]; removeImage: [index: number];
  adopt: [messageId: string, ids: string[]]; dismissDrafts: [messageId: string];
  resolveCardConfirmation: [runId: string, operationId: string, approved: boolean];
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
// 整理和重试不占用聊天入口，压缩仍需独占聊天上下文。
const blocked = computed(() => props.loading || running.value || !!props.study?.state.compacting);
const studyDisabled = computed(() => props.loading || !ready.value || studyBusy.value || !!props.study?.state.recovery);
const hasContent = computed(() => hasStudyContent(props.session));
const recoveryLabels = { prepare: "重试整理", save: "重试保存", recreate: "重新创建", restart: "重新整理" };
const detailsOpen = ref(false);
const studyTrigger = ref<HTMLButtonElement>();
const resultTrigger = ref<HTMLButtonElement>();
const details = ref<InstanceType<typeof AgentStudyDetails>>();
/** 按钮只显示后端报告的批次，不猜测未规划的进度。 */
const studyLabel = computed(() => {
  const state = props.study?.state;
  if (state?.phase === "saving") return "保存中…";
  if (state?.phase === "undoing") return "撤销中…";
  if (state?.phase !== "preparing") return "学习笔记";
  const progress = state.progress;
  if (!progress) return "准备中…";
  return studyStages[progress.stage] + (progress.total ? ' ' + progress.completed + '/' + progress.total : '');
});
/** 点击浮层外时只收起详情，保留输入焦点及正在进行的任务。 */
function outsideDetails(event: Event): void {
  const target = event.target as Node;
  if (!details.value?.$el.contains(target) && !studyTrigger.value?.contains(target) && !resultTrigger.value?.contains(target)) detailsOpen.value = false;
}
/** 仅展开时订阅全局事件，Esc 优先关闭浮层，避免触发卡片操作。 */
function escapeDetails(event: KeyboardEvent): void {
  if (event.key !== "Escape" || event.isComposing) return;
  event.stopPropagation();
  detailsOpen.value = false;
}
watch(detailsOpen, (open, _, cleanup) => {
  if (!open) return;
  document.addEventListener("pointerdown", outsideDetails);
  document.addEventListener("keydown", escapeDetails, true);
  cleanup(() => {
    document.removeEventListener("pointerdown", outsideDetails);
    document.removeEventListener("keydown", escapeDetails, true);
  });
});
// 新快照、取消和切换授权都替换调用列表，旧详情不能跟随到新任务。
watch(() => props.study?.state.calls, () => { detailsOpen.value = false; });
// 工作区可能早于持有组合函数的父组件销毁。
onBeforeUnmount(() => { clearTimeout(highlightTimer); props.study?.cancel?.(); });
const messageActionBusy = computed(() => blocked.value || studyBusy.value);
const regenerateDisabled = computed(() => messageActionBusy.value || !ready.value || !!props.readingImages);
const highlightedMessage = ref("");
let highlightTimer: ReturnType<typeof setTimeout> | undefined;

/** 仅允许对已落盘消息执行引用、分支和删除，避免流式临时节点引用失效。 */
function isPersistedMessage(message: AgentMessage): boolean {
  return Boolean(props.session?.messages.some(item => item.id === message.id));
}

/** 只要该消息之前存在已落盘的用户提问，即可倒回该轮重新生成。 */
function canRegenerateMessage(message: AgentMessage): boolean {
  const messages = props.session?.messages ?? [];
  const index = messages.findIndex(item => item.id === message.id);
  if (index < 0) return false;
  for (let i = index; i >= 0; i -= 1) {
    if (messages[i].role === "user" && messages[i].kind === "text") return true;
  }
  return false;
}

/** 该消息之后是否还有新的用户轮次；有后续轮次时需轻量确认再倒回重答。 */
function hasLaterTurns(message: AgentMessage): boolean {
  const messages = props.session?.messages ?? [];
  const index = messages.findIndex(item => item.id === message.id);
  if (index < 0) return false;
  return messages.slice(index + 1).some(item => item.role === "user" && item.kind === "text");
}

/** 仅当用户消息位于对话末尾（如删除旧回复后）才在用户气泡下显示快捷重新生成。 */
function isTrailingUserMessage(message: AgentMessage): boolean {
  const messages = props.session?.messages ?? [];
  return messages.length > 0 && messages[messages.length - 1].id === message.id;
}

/** 读取已发用户消息携带的引用元数据，缺字段或空摘要按无引用处理。 */
function messageQuote(message: AgentMessage): AgentMessageQuote | null {
  const raw = message.data?.quote as Record<string, unknown> | undefined;
  if (!raw || typeof raw.messageId !== "string" || typeof raw.excerpt !== "string" || !raw.excerpt.trim()) return null;
  return { messageId: raw.messageId, role: raw.role === "user" ? "user" : "assistant", excerpt: raw.excerpt };
}

/** 填充输入框顶部引用条并聚焦输入框，保留用户已有草稿。 */
function quoteMessage(message: AgentMessage): void {
  const excerpt = messageQuoteExcerpt(message.content);
  if (!excerpt) return;
  emit("quote", {
    messageId: message.id,
    role: message.role === "user" ? "user" : "assistant",
    excerpt,
  });
  void nextTick(() => composer.value?.querySelector("textarea")?.focus());
}

/** 点击气泡顶部引用条平滑定位到原消息并短暂高亮；原消息已被删除时静默忽略。 */
function jumpToMessage(messageId: string): void {
  const container = scroll.value;
  if (!container) return;
  const target = Array.from(container.querySelectorAll<HTMLElement>("[data-message-id]"))
    .find(el => el.dataset.messageId === messageId);
  if (!target) return;
  target.scrollIntoView?.({ behavior: "smooth", block: "center" });
  highlightedMessage.value = messageId;
  clearTimeout(highlightTimer);
  highlightTimer = setTimeout(() => { highlightedMessage.value = ""; }, 1600);
}
const { batches, active: activeBatch, choose, closeSelection } = useAgentDraftSelection(() => props.session);
// 破坏性操作只来自实时运行，历史消息和普通保存请求不能生成删除按钮。
const deletion = computed(() => {
  const run = props.run;
  if (!run || run.state !== "running" || run.sessionId !== props.session?.id) return null;
  return run.pendingCardConfirmation;
});
const decision = computed(() => deletion.value ?? (!running.value ? activeBatch.value : undefined));
const decisionBusy = computed(() => props.loading || !!props.study?.state.compacting || props.suspended === true
  || (!!deletion.value && props.answeringCardOperation === deletion.value.operationId));
watch(running, busy => { if (busy) closeSelection(); });

/** 定位回当前确认栏对应的草稿，避免滚动到同一会话的早期批次。 */
function inspectDrafts(): void {
  const section = scroll.value?.querySelector<HTMLElement>("[data-active-drafts]");
  section?.scrollIntoView?.({ block: "nearest" });
  section?.querySelector<HTMLInputElement>("input:not(:disabled)")?.focus({ preventScroll: true });
}

/** 只有明确选择才能采纳或授权删除。选中的 ID 保持原题顺序。 */
function decideCards(approved: boolean): void {
  const item = decision.value;
  if (!item || decisionBusy.value) return;
  if (item.action !== "adopt") {
    if (props.run && item.operationId === deletion.value?.operationId) emit("resolveCardConfirmation", props.run.id, item.operationId, approved);
    return;
  }
  if (approved && !item.selected.length) return;
  if (approved) emit("adopt", item.messageId, [...item.selected]);
  else emit("dismissDrafts", item.messageId);
  closeSelection();
}

/** 输入法和更上层的面板优先处理 Esc。普通回车绝不作为删除许可。 */
function cancelDecision(event: KeyboardEvent): void {
  if (!decision.value || decisionBusy.value || historyOpen.value || memoryOpen.value || props.childDetail
    || event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  event.stopPropagation();
  decideCards(false);
}
const { follow, selecting, trackScroll, followOutput, jumpToEnd } = useTranscriptScroll(scroll, () => props.session?.id, () => Boolean(props.childDetail || props.suspended || memoryOpen.value));
const baseline = ref(new Set<string>());
/** 一轮开始时记住历史身份，仅本轮新答案逐字显示，重新打开历史直接展示。 */
watch([() => props.session?.id, () => props.run?.id], () => {
  baseline.value = new Set(props.session?.messages.map(message => message.id) ?? []);
}, { immediate: true, flush: "sync" });
/** 当前计划在头部呈现；旧会话仅显示最后一条历史计划，避免整屏旧清单。 */
const historyMessages = computed(() => {
  const all = props.session?.messages ?? [];
  const lastPlan = [...all].reverse().find(message => message.kind === "plan")?.id;
  return all.filter(m => m.kind !== "running" && !(m.kind === "interrupted" && running.value)
    && (m.kind !== "plan" || (!props.session?.plan && m.id === lastPlan)));
});
/** 历史变化时才重新归并调用，流式输出仅追加临时消息，保持每组的输入引用不变。 */
const historyTimeline = computed(() => toolTimeline(historyMessages.value));
const timeline = computed(() => {
  const messages = historyMessages.value;
  const run = props.run;
  const streamed = run?.text && run.sessionId === props.session?.id && !messages.some(message => run.textMessageId ? message.id === run.textMessageId : message.content === run.text)
    ? { id: run.textMessageId || `${run.id}-stream`, role: "assistant", kind: "text", content: run.text, data: null }
    : null;
  // 实时思考必须排在流式正文之前，和落盘后的历史顺序一致。
  const liveReasoning = run && showReasoning.value
    ? { id: run.reasoningMessageId || `${run.id}-reasoning`, role: "assistant", kind: "reasoning", content: run.reasoning, data: { live: true } }
    : null;
  if (!liveReasoning && !streamed) return historyTimeline.value;
  const entries = [...historyTimeline.value];
  if (liveReasoning) entries.push({ message: liveReasoning });
  if (streamed) entries.push({ message: streamed });
  return entries;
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
const reviews = computed(() => historyMessages.value.filter(m => m.kind === "review"));
const activeReview = computed(() => selectedReview.value || reviews.value[reviews.value.length - 1]?.id);
const empty = computed(() => !timeline.value.length && !running.value);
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
watch([() => props.run?.sequence, () => historyMessages.value.length, () => timeline.value.length], followOutput, { flush: 'post' });
watch(() => props.session?.id, () => { selectedReview.value = ''; memoryOpen.value = false; highlightedMessage.value = ''; });
watch(() => props.session?.messages, messages => {
  if (selectedReview.value && !messages?.some(item => item.id === selectedReview.value)) selectedReview.value = '';
});
</script>
<template>
  <section class="agent-workspace relative flex h-full min-h-0 min-w-0 flex-1 flex-col bg-bg" aria-label="学习 Agent 工作区" @keydown.esc="cancelDecision">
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
        <!-- 当前计划是正文第一行折叠卡，历史计划已过滤以避免重复。 -->
        <AgentPlan v-if="autonomy.plan.steps.length" :plan="autonomy.plan" :evidence="autonomy.goal?.evidence" :criteria="autonomy.goal?.acceptanceCriteria" @open-child="emit('openChild', $event)" />
        <div v-if="empty" class="text-center">
          <AgentBookMark v-if="!recent.length" />
          <h1 class="welcome-title">{{ recent.length ? '接着上次学？' : '今天想学点什么？' }}</h1>
          <AgentRecentStudy v-if="recent.length" :topics="recent" :disabled="blocked || !ready || !!readingImages"
            @send="emit('send', $event)" @note="emit('action', 'note', $event)" />
        </div>
        <article v-for="{ message, following } in timeline" :key="message.id" :data-message-id="message.id" class="min-w-0" :aria-label="['agent_message', 'goal_round'].includes(message.kind) ? '任务状态' : message.role === 'user' ? '你' : '学习 Agent'" :class="[message.role === 'user' && message.kind !== 'agent_message' ? 'ml-auto flex max-w-[80%] flex-col items-end' : 'w-full', highlightedMessage === message.id ? 'msg-highlight' : '']">
          <template v-if="message.role === 'user' && message.kind === 'text'">
            <div class="w-fit max-w-full rounded-[22px] bg-bg-side px-5 py-3">
              <button v-if="messageQuote(message)" type="button" class="quote-chip mb-2 flex w-full items-start gap-1.5 rounded-lg border-l-2 border-accent bg-bg-paper/70 px-2.5 py-1.5 text-left text-[12px] text-ink-2 hover:bg-bg-paper" @click="jumpToMessage(messageQuote(message)!.messageId)">
                <AtSign :size="12" class="mt-0.5 shrink-0 text-accent-strong" aria-hidden="true" />
                <span class="line-clamp-2 break-words">{{ messageQuote(message)!.role === 'user' ? '你' : '学习 Agent' }}：{{ messageQuote(message)!.excerpt }}</span>
              </button>
              <AgentImages :images="messageImages(message)" />
              <div v-if="message.content" :data-agent-reply="message.id">
                <AgentText :text="message.content" :animate="false" @progress="followOutput" @note="emit('action', 'note', $event)" />
              </div>
            </div>
            <AgentMessageActions
              v-if="isPersistedMessage(message)"
              align="right"
              :text="message.content"
              :can-copy="!!message.content"
              :can-regenerate="isTrailingUserMessage(message)"
              :regenerate-disabled="regenerateDisabled"
              :can-quote="!!message.content"
              :can-branch="true"
              :can-delete="true"
              :busy="messageActionBusy"
              @regenerate="emit('regenerate', message.id)"
              @quote="quoteMessage(message)"
              @branch="emit('branch', message.id)"
              @delete="emit('deleteMessage', message.id)"
            />
          </template>
          <template v-else-if="message.kind === 'review'">
            <AgentReview v-if="message.id === activeReview && !running && !suspended" :key="JSON.stringify([session?.id, message.id, selectedPaths, session?.selectedPaths])" :flow="reviewFlow(message)" :ai-grading="aiGrading"
              :study-enabled="!!study && ready" :study-busy="studyDisabled" :study-label="studyBusy && !study?.state.compacting ? studyLabel : undefined" @study="study?.generate()"
              @summary="emit('send', $event)" @generate="emit('send', '请帮助我从允许范围内的笔记生成学习卡片')" />
            <button v-else class="ghost-btn border border-hairline" :disabled="running" @click="selectedReview = message.id">{{ running ? '正在准备复习…' : '打开这轮复习' }}</button>
          </template>
          <AgentDrafts v-else-if="message.kind === 'drafts'" :message="message" :disabled="blocked"
            :selection="batches.get(message.id)" :active="activeBatch?.messageId === message.id"
            :data-active-drafts="activeBatch?.messageId === message.id ? '' : undefined" @choose="choose" />
          <AgentReasoning v-else-if="message.kind === 'reasoning'" :text="message.content" :running="running && message.data?.live === true" />
          <AgentSafeToolCalls v-else-if="['tool_calls', 'exchange'].includes(message.kind)" :message="message" :following="following" :root-id="session?.id" />
          <AgentPlan v-else-if="message.kind === 'plan'" :message="message" :evidence="autonomy.goal?.evidence" :criteria="autonomy.goal?.acceptanceCriteria" @open-child="emit('openChild', $event)" />
          <AgentAutonomyNotice v-else-if="['agent_message', 'goal_round'].includes(message.kind)" :message="message" />
          <component :is="renderers[message.kind]" v-else-if="renderers[message.kind]" :message="message" :disabled="running" @action="(name: string, value: string) => emit('action', name, value)" />
          <template v-else>
            <div :data-agent-reply="message.role === 'assistant' && message.kind === 'text' ? message.id : undefined">
              <AgentText :text="message.content" :animate="animateMessage(message)" @progress="followOutput" @note="emit('action', 'note', $event)" />
            </div>
            <AgentMessageActions
              v-if="message.role === 'assistant' && message.kind === 'text' && message.content"
              align="left"
              :text="message.content"
              :can-copy="true"
              :can-regenerate="canRegenerateMessage(message)"
              :confirm-regenerate="hasLaterTurns(message)"
              :regenerate-disabled="regenerateDisabled"
              :can-quote="isPersistedMessage(message)"
              :can-branch="isPersistedMessage(message)"
              :can-delete="isPersistedMessage(message)"
              :busy="messageActionBusy"
              @regenerate="emit('regenerate', message.id)"
              @quote="quoteMessage(message)"
              @branch="emit('branch', message.id)"
              @delete="emit('deleteMessage', message.id)"
            />
            <AgentMessageActions
              v-else-if="['status', 'interrupted'].includes(message.kind) && isPersistedMessage(message)"
              align="left"
              :can-regenerate="canRegenerateMessage(message)"
              :confirm-regenerate="hasLaterTurns(message)"
              :regenerate-disabled="regenerateDisabled"
              :can-delete="true"
              :busy="messageActionBusy"
              @regenerate="emit('regenerate', message.id)"
              @delete="emit('deleteMessage', message.id)"
            />
          </template>
        </article>
        <div v-if="running && !deletion" class="space-y-3" role="status">
          <p class="flex items-center gap-2 text-[13px] text-ink-2"><span class="size-2 shrink-0 animate-pulse rounded-full bg-accent" />{{ run?.phase ?? '正在开始…' }}</p>
        </div>
      </div>
    </div>
    <AgentSelection v-if="!suspended && !childDetail && !memoryOpen" :container="scroll" :word-groups="wordGroups ?? []"
      :translate="study?.translate" :session-id="session?.id" @active="selecting = $event" @ask="askAbout" @added="collected" @lookup="word => study?.lookup(word)" />
    <footer ref="composer" class="composer-area relative shrink-0 px-4 pb-4 pt-2">
      <button v-if="!follow && !empty && !selecting" class="absolute bottom-full left-1/2 z-10 flex -translate-x-1/2 items-center gap-1 rounded-full border border-hairline bg-bg-paper px-3 py-1.5 text-xs text-ink-2 shadow-sm hover:text-ink" @click="jumpToEnd"><ArrowDown :size="14" />回到底部</button>
      <div v-if="study?.state.error || study?.state.result" class="mx-auto mb-2 flex max-w-[760px] flex-wrap items-center gap-2 rounded-xl bg-bg-side px-3 py-2 text-[13px]" role="status">
        <span v-if="study.state.error" class="min-w-0 flex-1 break-words text-danger">{{ study.state.error }}</span>
        <template v-if="study.state.result">
          <span class="min-w-0 flex-1 truncate" :title="study.state.result.path">{{ study.state.result.unchanged ? '没有新增内容' : '已保存' }} · {{ study.state.result.path }}</span>
          <button class="text-accent-strong hover:underline" :disabled="studyBusy" @click="emit('action', 'note', study.state.result.path)">打开笔记</button>
          <button v-if="study.state.result.changeId" class="text-ink-2 hover:underline" :disabled="blocked || studyBusy" @click="study.undo">撤销</button>
        </template>
        <button v-if="study.state.recovery" class="text-accent-strong hover:underline" :disabled="loading || studyBusy || !ready" @click="study.retry()">{{ recoveryLabels[study.state.recovery] }}</button>
        <button v-if="study.state.progress || study.state.calls?.length" ref="resultTrigger" class="text-ink-2 hover:underline" :aria-expanded="detailsOpen" @click="detailsOpen = !detailsOpen">详情</button>
        <button class="rounded-md p-1 hover:bg-bg-hover" :disabled="studyBusy" :aria-label="study.state.recovery ? '放弃整理' : '关闭笔记提示'" @click="study.cancel()"><X :size="14" /></button>
      </div>
      <AgentCardDecision v-if="decision" :key="decision.action === 'adopt' ? decision.messageId : decision.operationId"
        :decision="decision" :busy="decisionBusy" @decide="decideCards" @inspect="inspectDrafts" />
      <AgentComposer :key="session?.id" class="mx-auto w-full max-w-[760px]" :draft="draft" :selected-paths="selectedPaths" :quoted-message="quotedMessage" :notes="notes" :ready="ready" :running="running" :loading="loading || !!study?.state.compacting" :error="error"
        :images="images" :reading-images="readingImages" @paste-images="emit('pasteImages', $event)" @remove-image="emit('removeImage', $event)" @clear-quote="emit('clearQuote')"
        @send="emit('send', $event)" @stop="emit('stop')" @draft="emit('draft', $event)" @scope="emit('scope', $event)" @settings="emit('settings')">
        <template #context>
          <AgentContextGauge :usage="session?.contextUsage" :provider="provider" :can-compact="!!study && !empty && ready && !blocked && !studyDisabled" :busy="study?.state.compacting"
            @compact="study?.compact()" @settings="emit('settings')" />
        </template>
        <template #study>
          <template v-if="study">
            <button ref="studyTrigger" type="button" class="study-button min-w-0" :data-phase="study.state.phase"
              :title="study.state.phase === 'preparing' ? '查看整理详情' : !hasContent ? '有完整回答或正式复习后即可整理' : '将本次学习整理成 Markdown 笔记'"
              :aria-expanded="study.state.phase === 'preparing' ? detailsOpen : undefined"
              :disabled="study.state.phase !== 'preparing' && (studyDisabled || !hasContent)"
              @click="study.state.phase === 'preparing' ? detailsOpen = !detailsOpen : study.generate()">
              <LoaderCircle v-if="study.state.phase !== 'idle'" class="shrink-0 animate-spin" :size="15" /><NotebookPen v-else :size="15" :stroke-width="1.8" />
              <span class="truncate">{{ studyLabel }}</span>
            </button>
            <button v-if="study.state.phase === 'preparing'" type="button" class="shrink-0 rounded-md p-1 text-ink-2 hover:bg-bg-hover" aria-label="取消整理" title="取消整理" @click="study.cancel()"><X :size="15" /></button>
            <AgentStudyDetails v-if="detailsOpen" ref="details" :progress="study.state.progress ?? null" :calls="study.state.calls ?? []"
              :preparing="study.state.phase === 'preparing'" @close="detailsOpen = false" />
          </template>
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
.msg-highlight { border-radius: 16px; outline: 2px solid color-mix(in srgb, var(--qc-accent) 45%, transparent); outline-offset: 6px; transition: outline-color 300ms; }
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
