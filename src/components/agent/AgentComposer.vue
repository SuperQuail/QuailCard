<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ArrowUp, AtSign, Settings, Square, X } from "@lucide/vue";
import type { NoteSummary } from "../../domain/types";
import type { AgentImage, AgentMessageQuote } from "../../domain/agent";
import { clipboardImages } from "../../services/agentImages";
import { looksLikeBilibili } from "../../services/videoLink";
import AgentImages from "./AgentImages.vue";
import AgentMentionList from "./AgentMentionList.vue";
import VirtualScrollbar from "../VirtualScrollbar.vue";
import {
  applyMention,
  buildMentionCandidates,
  detectMention,
  matchMentionCandidates,
  mentionKindOf,
  mentionLabelOf,
  nextSelectedPaths,
  parentPathOf,
  pushRecentPath,
  removedSelectedPaths,
  type MentionCandidate,
} from "./agentMentionCandidates";
import { MENTION_ICONS, MENTION_KIND_LABELS } from "./agentMentionIcons";

/** 候选浮层 id：输入框通过 aria-controls / aria-activedescendant 关联。 */
const MENTION_LIST_ID = "agent-mention-listbox";
/** 已选标签滚动容器。 */
const selectedScroll = ref<HTMLElement | null>(null);

const props = defineProps<{
  draft: string; selectedPaths: string[];
  quotedMessage?: AgentMessageQuote | null;
  images?: AgentImage[]; readingImages?: boolean;
  notes: NoteSummary[]; ready: boolean; running: boolean; loading: boolean; error: string;
}>();
const emit = defineEmits<{
  send: [text: string]; stop: []; draft: [text: string]; scope: [paths: string[]];
  clearQuote: [];
  settings: [];
  pasteImages: [files: File[]]; removeImage: [index: number];
}>();

const textarea = ref<HTMLTextAreaElement | null>(null);
/** 本地镜像：选中候选后立即回写正文并恢复光标，不依赖父级是否已同步草稿。 */
const text = ref(props.draft);
const mention = ref<{ start: number; query: string } | null>(null);
/** Esc 关闭后记住该触发位置，草稿保留且不会立刻重开。 */
const dismissedStart = ref<number | null>(null);
const activeIndex = ref(0);
/** 中文输入法组字期间不更新候选，也不响应 Enter / Tab / Esc。 */
const composing = ref(false);
/** 最近使用只放在内存：属于本次界面会话的排序偏好，不写入全局存储。 */
const recentPaths = ref<string[]>([]);

const canSend = computed(() => (!!text.value.trim() || !!props.images?.length) && props.ready && !props.running && !props.loading && !props.readingImages);
/** 检测到 B 站链接时给出提示，实际解析与取字仍由后端工具完成。 */
const videoLinkHint = computed(() => looksLikeBilibili(text.value));
/** 候选全集：笔记文件加上由路径推导的文件夹。 */
const allCandidates = computed(() => buildMentionCandidates(props.notes));
/** 浮层候选：按当前关键词过滤，最近使用优先，已引用项标注但不隐藏。 */
const candidates = computed(() => matchMentionCandidates(allCandidates.value, mention.value?.query ?? "", recentPaths.value, props.selectedPaths));
/** 是否存在任何可引用的资料：空库与"没有匹配"必须分开提示。 */
const hasDocuments = computed(() => allCandidates.value.length > 0);
const mentionOpen = computed(() => !!mention.value && dismissedStart.value !== mention.value.start && !composing.value);
/** 键盘提示只在候选打开时出现；底栏其余时间保持安静，不重复占位。 */
const keyboardHint = computed(() => (mentionOpen.value ? "↑↓ 选择 · Enter 确认 · Esc 关闭" : ""));
let resizeObserver: ResizeObserver | undefined;
let observedWidth = 0;

/** Ctrl+V 与系统粘贴均通过 paste 事件；含图片时保留随附纯文字及选区替换语义。 */
function paste(event: ClipboardEvent): void {
  const files = clipboardImages(event.clipboardData);
  if (!files.length) return;
  event.preventDefault();
  if (props.loading || props.running || props.readingImages) return;
  const pasted = event.clipboardData?.getData("text/plain");
  const element = textarea.value;
  if (pasted && element) {
    const next = text.value.slice(0, element.selectionStart) + pasted + text.value.slice(element.selectionEnd);
    text.value = next;
    emit("draft", next);
  }
  emit("pasteImages", files);
}

/** 输入高度随草稿与窗口宽度变化，超过上限后仅在输入框内滚动。 */
function resizeInput(): void {
  const element = textarea.value;
  if (!element) return;
  element.style.height = "0px";
  element.style.height = `${Math.min(200, Math.max(48, element.scrollHeight))}px`;
  element.style.overflowY = element.scrollHeight > 200 ? "auto" : "hidden";
}
/** 依据当前光标重新判定触发；范围变化即视为过期选区，回到首项。 */
function syncMention(fromInput: boolean): void {
  const element = textarea.value;
  const caret = element?.selectionStart ?? text.value.length;
  const range = detectMention(text.value, caret);
  const previous = mention.value;
  mention.value = range;
  if (!range) {
    dismissedStart.value = null;
    activeIndex.value = 0;
    return;
  }
  const changed = !previous || previous.start !== range.start || previous.query !== range.query;
  if (fromInput && range.query === "") dismissedStart.value = null;
  if (changed || fromInput) activeIndex.value = 0;
  else if (activeIndex.value >= candidates.value.length) activeIndex.value = 0;
}
/** 焦点移出：丢弃进行中的触发与高亮，避免过期选区被后续按键或点击误用。 */
function blur(): void {
  mention.value = null;
  activeIndex.value = 0;
  composing.value = false;
}
/** 光标被键盘移动后重新判定；Esc 关闭状态与高亮都按新位置重算。 */
function caretMoved(event: KeyboardEvent): void {
  if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) syncMention(false);
}
/** 输入事件：同步草稿、触发判定与高度。 */
function input(event: Event): void {
  const value = (event.target as HTMLTextAreaElement).value;
  text.value = value;
  emit("draft", value);
  if (!composing.value) syncMention(true);
  resizeInput();
}
/** 组字开始：候选浮层先收起，避免拼音串被当成关键词。 */
function compositionStart(): void {
  composing.value = true;
}
/** 组字结束：按最终文本重新判定一次。 */
function compositionEnd(event: CompositionEvent): void {
  composing.value = false;
  const value = (event.target as HTMLTextAreaElement).value;
  text.value = value;
  emit("draft", value);
  syncMention(true);
  resizeInput();
}
/** 关闭浮层但保留草稿与光标。 */
function dismiss(): void {
  dismissedStart.value = mention.value?.start ?? null;
}
/** 键盘上下移动高亮，到头循环。 */
function move(step: number): void {
  const total = candidates.value.length;
  if (!total) return;
  activeIndex.value = (activeIndex.value + step + total) % total;
}
/** 选中候选：移除当前 `@关键词`、去重追加引用、记录最近使用并恢复光标。 */
function select(index: number): void {
  const range = mention.value;
  const candidate: MentionCandidate | undefined = candidates.value[index];
  if (!range || !candidate) return;
  if (!allCandidates.value.some(item => item.path === candidate.path)) return;
  const next = applyMention(text.value, range);
  if (!next) return;
  text.value = next.text;
  emit("draft", next.text);
  const merged = nextSelectedPaths(props.selectedPaths, candidate.path);
  if (merged) emit("scope", merged);
  recentPaths.value = pushRecentPath(recentPaths.value, candidate.path);
  mention.value = null;
  dismissedStart.value = null;
  activeIndex.value = 0;
  void nextTick(() => {
    const element = textarea.value;
    if (!element) return;
    element.focus();
    element.setSelectionRange(next.caret, next.caret);
    resizeInput();
  });
}
/** 点击与键盘发送共用条件，避免空白或加载中的请求。 */
function send(): void {
  if (canSend.value) emit("send", text.value);
}
/**
 * 键盘：浮层打开时 Enter / Tab 只确认候选（候选无效时仅关闭浮层，绝不误发消息），
 * Esc 关闭并保留草稿；其余情况保持原有发送与换行语义。
 */
function keydown(event: KeyboardEvent): void {
  const ime = event.isComposing || event.keyCode === 229 || composing.value;
  if (mentionOpen.value && !ime) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      dismiss();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      move(event.key === "ArrowDown" ? 1 : -1);
      return;
    }
    const confirmKey = event.key === "Tab" || (event.key === "Enter" && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey);
    if (confirmKey) {
      event.preventDefault();
      if (candidates.value.length) select(activeIndex.value);
      else dismiss();
      return;
    }
  }
  if (event.key === "Backspace" && !ime && !mentionOpen.value) {
    const element = textarea.value;
    if (element && element.selectionStart === 0 && element.selectionEnd === 0 && props.selectedPaths.length) {
      event.preventDefault();
      removeSelected(props.selectedPaths[props.selectedPaths.length - 1]);
      return;
    }
  }
  if (event.key !== "Enter" || ime || event.shiftKey || event.ctrlKey || event.altKey || event.metaKey) return;
  event.preventDefault();
  send();
}
/** 移除单个引用；空选择表示恢复全库检索。 */
function removeSelected(path: string): void {
  const next = removedSelectedPaths(props.selectedPaths, path);
  if (next) emit("scope", next);
}
/** 已选标签的显示名与父目录，区分同名文件。 */
function chipLabel(path: string): string {
  return mentionLabelOf(path);
}
function chipParent(path: string): string {
  return parentPathOf(path);
}
function chipTitle(path: string): string {
  return `${MENTION_KIND_LABELS[mentionKindOf(path)]} · ${path}`;
}
/** 父级清空或恢复草稿后同步输入框高度与本地镜像。 */
watch(() => props.draft, value => {
  if (value !== text.value) text.value = value;
  resizeInput();
}, { flush: "post" });
/** 引用范围变化后高亮可能越界。 */
watch(() => props.selectedPaths, () => {
  if (activeIndex.value >= candidates.value.length) activeIndex.value = 0;
});
/** 只响应宽度变化，避免高度调整触发观察器循环。 */
onMounted(() => {
  resizeInput();
  if (typeof ResizeObserver === "undefined") return;
  resizeObserver = new ResizeObserver(entries => {
    const width = entries[0]?.contentRect.width ?? 0;
    if (width !== observedWidth) { observedWidth = width; resizeInput(); }
  });
  if (textarea.value) resizeObserver.observe(textarea.value);
});
/** 组件退出时释放尺寸监听。 */
onBeforeUnmount(() => resizeObserver?.disconnect());
</script>

<template>
  <div class="space-y-3">
    <p v-if="error" class="px-3 text-[13px] text-danger" role="alert">{{ error }}</p>
    <div v-if="!ready" class="flex flex-wrap items-center justify-between gap-2 rounded-2xl bg-bg-side px-4 py-3 text-[13px]">
      <span>先配置模型，即可使用 Agent。</span>
      <button class="ghost-btn" @click="emit('settings')"><Settings :size="15" />模型设置</button>
    </div>
    <div class="composer-box relative bg-bg-paper">
      <!-- 候选浮层脱离文档流，出现在输入框上方，不改变输入框高度。 -->
      <AgentMentionList v-if="mentionOpen" :candidates="candidates" :active-index="activeIndex" :query="mention?.query ?? ''" :has-documents="hasDocuments" :list-id="MENTION_LIST_ID"
        @select="select" @hover="activeIndex = $event" />
      <div v-if="selectedPaths.length" ref="selectedScroll" class="soft-scrollbar mb-2 flex max-h-20 flex-wrap gap-1.5 overflow-y-auto px-2" role="list" aria-label="已引用资料">
        <span v-for="path in selectedPaths" :key="path" role="listitem" class="inline-flex max-w-full items-center gap-1 rounded-lg bg-bg-side py-1 pl-2 text-[12px] text-ink-2" :title="chipTitle(path)">
          <component :is="MENTION_ICONS[mentionKindOf(path)]" :size="13" class="shrink-0 text-ink-3" />
          <span class="truncate">{{ chipLabel(path) }}</span>
          <span v-if="chipParent(path)" class="hidden max-w-[40%] truncate text-[11px] text-ink-3 sm:inline">{{ chipParent(path) }}</span>
          <button class="grid size-6 shrink-0 place-items-center rounded hover:bg-bg-hover" :aria-label="`移除引用 ${path}`" title="移除引用" @click="removeSelected(path)"><X :size="13" /></button>
        </span>
      </div>
      <VirtualScrollbar :target="selectedScroll" />
      <div v-if="quotedMessage" class="quote-preview mb-2 flex items-start gap-2 rounded-xl border-l-2 border-accent bg-bg-side px-3 py-2 text-[12px] text-ink-2" role="region" aria-label="引用消息预览">
        <AtSign :size="13" class="mt-0.5 shrink-0 text-accent-strong" aria-hidden="true" />
        <div class="min-w-0 flex-1">
          <span class="mr-1.5 font-medium text-ink">{{ quotedMessage.role === 'user' ? '引用「你」' : '引用「学习 Agent」' }}</span>
          <span class="line-clamp-2 break-words text-ink-2">{{ quotedMessage.excerpt }}</span>
        </div>
        <button type="button" class="grid size-6 shrink-0 place-items-center rounded hover:bg-bg-hover" aria-label="取消引用消息" title="取消引用" @click="emit('clearQuote')"><X :size="13" /></button>
      </div>
      <AgentImages :images="images ?? []" editable :disabled="running || readingImages" @remove="emit('removeImage', $event)" />
      <p v-if="readingImages" class="px-2 text-[12px] text-ink-2" role="status">正在读取图片…</p>
      <p v-if="videoLinkHint" class="px-2 text-[12px] text-ink-2" role="status">
        检测到 B 站链接：发送后 Agent 会先取字，需要成文时说一声即可。
      </p>
      <textarea ref="textarea" :value="text" rows="1" class="block min-h-12 w-full resize-none border-0 bg-transparent px-2 py-2 text-[16px] leading-7 text-ink placeholder:text-ink-2 focus-visible:!outline-none"
        aria-label="给 Agent 发消息" placeholder="问点什么，输入 @ 引用资料…" :disabled="loading"
        :aria-expanded="mentionOpen" :aria-controls="mentionOpen ? MENTION_LIST_ID : undefined" :aria-activedescendant="mentionOpen && candidates.length ? `${MENTION_LIST_ID}-option-${activeIndex}` : undefined"
        @input="input" @keydown="keydown" @keyup="caretMoved" @paste="paste" @click="syncMention(false)" @blur="blur" @compositionstart="compositionStart" @compositionend="compositionEnd" />
      <!-- 底栏固定单行：窄窗只压缩间距，不换行、不堆叠提示。 -->
      <div class="composer-tools flex items-center">
        <!-- 左侧底栏的两个具名插槽：上下文占用指示器与「学习笔记」按钮由工作区注入。 -->
        <slot name="context" />
        <slot name="study" />
        <span class="min-w-0 flex-1" />
        <span v-if="keyboardHint" class="hidden min-w-0 truncate text-[12px] text-ink-3 sm:inline" role="status">{{ keyboardHint }}</span>
        <button v-if="running" class="composer-action grid size-9 shrink-0 place-items-center rounded-full transition-colors" aria-label="停止生成" title="停止生成" @click="emit('stop')"><Square :size="14" fill="currentColor" /><span class="sr-only">停止</span></button>
        <button v-else class="composer-action grid size-9 shrink-0 place-items-center rounded-full transition-colors" aria-label="发送" title="发送" :disabled="!canSend" @click="send"><ArrowUp :size="20" :stroke-width="2.25" /><span class="sr-only">发送</span></button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.composer-box {
  border: 1px solid var(--qc-hairline); border-radius: 22px; padding: 11px 12px 11px 13px;
  box-shadow: 0 2px 4px rgb(45 40 31 / 2%), 0 9px 28px rgb(45 40 31 / 4%);
  transition: border-color 150ms, box-shadow 150ms;
}
.composer-box:focus-within {
  border-color: color-mix(in srgb, var(--qc-accent) 42%, var(--qc-hairline));
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--qc-accent) 7%, transparent), 0 9px 28px rgb(45 40 31 / 5%);
}
.composer-box textarea { font-size: 15px; line-height: 1.75; padding-left: 6px; }
.composer-box textarea::placeholder { color: color-mix(in srgb, var(--qc-ink-2) 42%, var(--qc-ink-3)); }
.composer-tools { gap: 7px; margin-top: 12px; }
@container agent (max-width: 400px) {
  .composer-tools { gap: 4px; }
  .composer-tools [role=status] { display: none; }
  .composer-box { padding: 8px 9px; border-radius: 18px; }
  .composer-box textarea { font-size: 14px; }
}
/* 与全局表单重置同处未分层样式，确保 currentColor 不被 color: inherit 覆盖。 */
.composer-action {
  background-color: var(--qc-accent-strong);
  color: var(--qc-bg-paper);
}
.composer-action:hover:not(:disabled) {
  background-color: var(--qc-accent);
}
.composer-action:disabled {
  background-color: var(--qc-bg-active);
  color: var(--qc-accent-strong);
  cursor: default;
}
</style>
