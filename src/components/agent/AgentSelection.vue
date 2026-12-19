<script setup lang="ts">
import { BookOpen, BookPlus, Copy, Languages, LoaderCircle, MessageCircleQuestionMark, RefreshCw, Sparkles, Volume2, X } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { normalizeLookupCandidate } from "../../domain/dictionaryMeta";
import {
  clampPanelPosition,
  classifySelection,
  composeAskDraft,
  extractExampleSentence,
  selectionActions,
  type AskIntent,
  type SelectionKind,
} from "../../domain/textSelection";
import type { AppendWordGroupResult } from "../../domain/types";
import { synthesizeSpeech } from "../../services/stores/reviewStore";
import { resolveError } from "../../utils/errorMessage";
import { clampSelectionBarToViewport, visualViewportSize } from "../../utils/viewport";
import { isAndroid } from "../../services/platform";
import { useBackLayer } from "../../composables/useBackLayer";
import { speakSelectedText, stopTextSpeech } from "../../services/textSpeech";
import { speechHighlight } from "../../services/speechHighlight";
import TextSpeechPlayer from "../TextSpeechPlayer.vue";
import WordLookupPopover from "../WordLookupPopover.vue";

/**
 * Agent 正文的划词浮条：查词、发音、收词、翻译、复制、解释与追问。
 *
 * 组件只读取滚动容器内的真实选区，不直接调用模型或 Tauri：
 * 翻译走 props.translate，查词与收词复用笔记页的 WordLookupPopover（ECDICT）。
 * 任何浮层打开期间都会 emit active(true)，由壳层暂停自动跟随滚动。
 */
const props = defineProps<{
  /** Agent 正文滚动容器；选区必须落在其中的 [data-agent-reply] 内。 */
  container: HTMLElement | null;
  /** 可收入生词的单词组列表：由壳层透传，组件不直连 store。 */
  wordGroups: Array<{ path: string; title: string }>;
  /** 选区翻译：由壳层用当前配置的模型完成，组件不追加聊天消息。 */
  translate?: (text: string) => Promise<string>;
  /** 会话 id：切换会话时清空浮层，避免上一会话的选区残留。 */
  sessionId?: string;
}>();

const emit = defineEmits<{
  /** 选区或浮层占用中（true）/ 全部释放（false）。 */
  active: [value: boolean];
  /** 解释或追问的草稿文案，由壳层填入发送框。 */
  ask: [text: string];
  /** 收词结果，用于刷新文件列表与卡片统计。 */
  added: [result: AppendWordGroupResult];
  /** 查词行为，用于学习记录。 */
  lookup: [word: string, example: string];
}>();

/** 浮条状态：文本、分类与落位在鼠标抬起时一次算定，后续不再读 DOM。 */
interface SelectionState {
  range: Range;
  text: string;
  kind: SelectionKind;
  example: string;
  x: number;
  y: number;
  below: boolean;
  /** 选区底边：查词与翻译浮窗都以它为锚，保证不遮挡选区本身。 */
  bottom: number;
}

/** 查词浮窗状态。 */
interface LookupState {
  word: string;
  example: string;
  x: number;
  y: number;
}

/** 翻译浮窗状态：失败保留原文，支持重试。 */
interface TranslationState {
  source: string;
  x: number;
  y: number;
  loading: boolean;
  result: string;
  error: string;
}

const selection = ref<SelectionState | null>(null);
const wordLookup = ref<LookupState | null>(null);
const translation = ref<TranslationState | null>(null);
/** 正在正文中拖选：按下即占用，壳层暂停自动跟随，避免流式输出把选区顶出视口。 */
const dragging = ref(false);
const speechOwner = Symbol("agent-selection");
const copied = ref(false);
const barRef = ref<HTMLElement | null>(null);
const panelRef = ref<HTMLElement | null>(null);
/** 翻译请求令牌：浮窗关闭或重试后，迟到的结果不再写回。 */
let translateToken = 0;
let copyTimer: number | null = null;
let boundContainer: HTMLElement | null = null;

/** 翻译浮窗的最大宽高：窄窗下按视口收缩，内部滚动，保证按钮始终可点。 */
const PANEL_MAX_WIDTH = 360;
const PANEL_MAX_HEIGHT = 320;
const PANEL_MARGIN = 12;

const actions = computed(() => (selection.value ? selectionActions(selection.value.kind) : null));

/** 浮条位置：上方放不下时由纯函数改到选区下方。 */
const barStyle = computed(() => {
  const current = selection.value;
  if (!current) return {};
  return {
    left: `${current.x}px`,
    top: `${current.y}px`,
    transform: current.below ? "translate(-50%, 0)" : "translate(-50%, -100%)",
  };
});

/** 翻译浮窗位置：夹在视口内，窄窗按实际可用宽高收缩，避免贴边溢出。 */
const panelStyle = computed(() => {
  const current = translation.value;
  if (!current) return {};
  const view = visualViewportSize();
  const width = Math.min(PANEL_MAX_WIDTH, Math.max(240, view.width - PANEL_MARGIN * 2));
  const height = Math.min(PANEL_MAX_HEIGHT, Math.max(160, view.height - PANEL_MARGIN * 2));
  const placement = clampPanelPosition(
    { x: current.x, y: current.y },
    view,
    { width, height },
    PANEL_MARGIN,
  );
  return { left: `${placement.left}px`, top: `${placement.top}px`, width: `${width}px`, maxHeight: `${height}px` };
});

/** 任一浮层或拖选占用即视为 active；壳层据此暂停自动滚动。 */
const active = computed(() => Boolean(dragging.value || selection.value || wordLookup.value || translation.value));
watch(active, (value) => emit("active", value));

/** 选区必须落在滚动容器内的 Agent 正文里；工具与其他面板不触发浮条。 */
function replyElement(node: Node | null): HTMLElement | null {
  if (!node) return null;
  const element = node.nodeType === Node.ELEMENT_NODE ? (node as HTMLElement) : node.parentElement;
  return element?.closest<HTMLElement>("[data-agent-reply]") ?? null;
}

/** 事件是否来自组件自己的浮层：浮层上的点击不重新取选区。 */
function insideOverlay(target: EventTarget | null): boolean {
  return target instanceof Node
    && Boolean(barRef.value?.contains(target) || panelRef.value?.contains(target));
}

/** 读取真实选区并生成浮条状态；选区无效或不在正文内时收起浮条。 */
function captureSelection(): void {
  const container = props.container;
  const domSelection = window.getSelection();
  if (!container || !domSelection || domSelection.isCollapsed || domSelection.rangeCount === 0) {
    selection.value = null;
    return;
  }
  const range = domSelection.getRangeAt(0);
  if (!container.contains(range.commonAncestorContainer)) {
    selection.value = null;
    return;
  }
  const reply = replyElement(range.commonAncestorContainer);
  const kind = reply ? classifySelection(domSelection.toString()) : null;
  if (!reply || !kind) {
    selection.value = null;
    return;
  }
  const rect = range.getBoundingClientRect();
  // 几何不可用（隐藏节点、测试环境）时不显示浮条，避免落到视口左上角。
  if (rect.width === 0 && rect.height === 0) return;
  const placement = clampSelectionBarToViewport(rect, {
    halfWidth: Math.min(220, window.innerWidth / 2 - 8), barHeight: window.innerWidth < 456 ? 96 : 40,
  });
  const text = domSelection.toString().trim();
  selection.value = {
    range: range.cloneRange(),
    text,
    kind,
    example: selectionActions(kind).lookup ? extractExampleSentence(reply.textContent ?? "", text) : "",
    x: placement.x,
    y: placement.y,
    below: placement.below,
    bottom: rect.bottom,
  };
}

/** 鼠标抬起结束拖选并取选区；浮层自身的点击不参与。 */
function handleMouseUp(event: MouseEvent): void {
  if (event.button !== 0 || insideOverlay(event.target)) return;
  dragging.value = false;
  captureSelection();
}

/** 键盘选词（Shift+方向键 / Ctrl+A）同样展示浮条。 */
function handleKeyUp(event: KeyboardEvent): void {
  if (event.shiftKey || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a")) {
    captureSelection();
  }
}

/** 失焦时结束拖选占用，避免鼠标在窗口外抬起导致 active 卡住。 */
function handleBlur(): void {
  dragging.value = false;
}

/**
 * 鼠标按下：在正文里开始拖选时立即占用（暂停跟随），并收起旧浮条；
 * 其余位置按下则收起浮层。不阻止默认行为，链接点击与系统复制照常工作。
 */
function handleMouseDown(event: MouseEvent): void {
  if (insideOverlay(event.target)) return;
  const target = event.target instanceof Node ? event.target : null;
  const inReply = Boolean(target && props.container?.contains(target) && replyElement(target));
  if (translation.value) closeTranslation();
  selection.value = null;
  dragging.value = inReply && event.button === 0;
}

/**
 * Esc 由划词层消费且不穿透：捕获阶段拦截并立即停止传播，
 * 避免同时关掉会话面板或发送框浮层。查词浮窗也在这里统一收起。
 */
function handleKeyDown(event: KeyboardEvent): void {
  if (event.key !== "Escape" || event.isComposing) return;
  if (!dragging.value && !selection.value && !wordLookup.value && !translation.value) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  dragging.value = false;
  if (wordLookup.value) {
    wordLookup.value = null;
    return;
  }
  if (translation.value) {
    closeTranslation();
    return;
  }
  selection.value = null;
}

/** Android 触屏选区只触发 selectionchange，防抖后与 mouseup 走同一捕获入口。 */
let touchSelectionTimer: number | null = null;
function handleTouchSelectionChange(): void {
  if (!isAndroid.value) return;
  if (touchSelectionTimer !== null) window.clearTimeout(touchSelectionTimer);
  touchSelectionTimer = window.setTimeout(() => { touchSelectionTimer = null; captureSelection(); }, 150);
}

/** Android 返回键：只收起本组件自己的选区与浮窗，未打开任何一层时返回 false。 */
useBackLayer(() => {
  if (wordLookup.value) { wordLookup.value = null; return true; }
  if (translation.value) { closeTranslation(); return true; }
  if (selection.value) { selection.value = null; return true; }
  if (dragging.value) { dragging.value = false; return true; }
  return false;
});

/** 容器滚动后浮条坐标会与文字错位，直接收起；已打开的浮窗保持不动。 */
function handleContainerScroll(): void {
  selection.value = null;
}

/** 绑定/解绑滚动监听：容器由壳层在挂载后才给出，需要跟随变化。 */
function bindContainer(container: HTMLElement | null): void {
  if (boundContainer === container) return;
  boundContainer?.removeEventListener("scroll", handleContainerScroll);
  boundContainer = container;
  boundContainer?.addEventListener("scroll", handleContainerScroll, { passive: true });
}
watch(() => props.container, bindContainer, { immediate: true });

/** 切换会话时清空全部浮层，避免上一会话的选区与译文残留。 */
watch(() => props.sessionId, () => closeAll());

/** 收起全部浮层并停止朗读。 */
function closeAll(): void {
  translateToken += 1;
  dragging.value = false;
  selection.value = null;
  wordLookup.value = null;
  translation.value = null;
  stopTextSpeech(speechOwner);
}

/** 收起浮条并清除浏览器选区，释放 active 让自动跟随恢复。 */
function closeSelection(): void {
  selection.value = null;
  window.getSelection()?.removeAllRanges();
}

/** 打开查词与收词浮窗（两者共用同一入口：目标单词组在浮窗内选择）。 */
function openLookup(): void {
  const current = selection.value;
  const word = current ? normalizeLookupCandidate(current.text) : null;
  if (!current || !word) return;
  wordLookup.value = { word, example: current.example, x: current.x, y: current.bottom };
  emit("lookup", word, current.example);
  selection.value = null;
}

/** 只有点击才发送选区；单词使用词典真人发音，其余正文交给 DeepSeek。 */
function speakSelection(): void {
  const current = selection.value;
  if (!current) return;
  const word = current.kind === "word" ? normalizeLookupCandidate(current.text) : null;
  closeSelection();
  void speakSelectedText(word ?? current.text, {
    owner: speechOwner,
    plainText: true,
    highlight: word ? undefined : speechHighlight(current.range),
    synthesize: word ? synthesizeSpeech : undefined,
  });
}

/** 请求译文：结果只写入当前浮窗，迟到的响应按令牌丢弃。 */
async function requestTranslation(): Promise<void> {
  const state = translation.value;
  if (!state || !props.translate) return;
  const token = ++translateToken;
  state.loading = true;
  state.error = "";
  state.result = "";
  try {
    const result = (await props.translate(state.source)).trim();
    if (token !== translateToken) return;
    if (result) state.result = result;
    else state.error = "未获得译文，可重试";
  } catch (error) {
    if (token !== translateToken) return;
    state.error = resolveError(error) || "翻译失败";
  } finally {
    if (token === translateToken) state.loading = false;
  }
}

/** 在独立浮窗中翻译选区；不向主会话追加任何消息。 */
function translateSelection(): void {
  const current = selection.value;
  if (!current) return;
  translation.value = {
    source: current.text,
    x: current.x,
    y: current.bottom,
    loading: true,
    result: "",
    error: "",
  };
  selection.value = null;
  void requestTranslation();
}

/** 收起翻译浮窗：令牌作废，迟到的译文不会再写回。 */
function closeTranslation(): void {
  translateToken += 1;
  translation.value = null;
}

/** 失败后重试同一段原文。 */
function retryTranslation(): void {
  if (translation.value && !translation.value.loading) void requestTranslation();
}

/** 写入剪贴板：优先异步剪贴板，不可用时回退到临时文本框。 */
async function writeClipboard(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
    } else {
      const area = document.createElement("textarea");
      area.value = text;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    copied.value = true;
    if (copyTimer !== null) window.clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => { copied.value = false; copyTimer = null; }, 1500);
  } catch {
    copied.value = false;
  }
}

/** 复制选区原文。 */
function copySelection(): void {
  const text = selection.value?.text;
  if (text) void writeClipboard(text);
}

/** 复制译文。 */
function copyTranslation(): void {
  const text = translation.value?.result;
  if (text) void writeClipboard(text);
}

/** 把选区作为问题背景填入草稿；原消息内容保持不变。 */
function ask(intent: AskIntent): void {
  const current = selection.value;
  if (!current) return;
  emit("ask", composeAskDraft(intent, current.text));
  closeSelection();
}

onMounted(() => {
  window.addEventListener("mouseup", handleMouseUp);
  window.addEventListener("keyup", handleKeyUp);
  window.addEventListener("mousedown", handleMouseDown);
  window.addEventListener("blur", handleBlur);
  // 捕获阶段注册：Esc 在划词层内消费，不穿透到会话面板与发送框。
  window.addEventListener("keydown", handleKeyDown, true);
  document.addEventListener("selectionchange", handleTouchSelectionChange);
});

onBeforeUnmount(() => {
  window.removeEventListener("mouseup", handleMouseUp);
  window.removeEventListener("keyup", handleKeyUp);
  window.removeEventListener("mousedown", handleMouseDown);
  window.removeEventListener("blur", handleBlur);
  window.removeEventListener("keydown", handleKeyDown, true);
  document.removeEventListener("selectionchange", handleTouchSelectionChange);
  if (touchSelectionTimer !== null) { window.clearTimeout(touchSelectionTimer); touchSelectionTimer = null; }
  bindContainer(null);
  // 卸载时响应式监听已停止，主动归还滚动控制权。
  if (active.value) emit("active", false);
  if (copyTimer !== null) { window.clearTimeout(copyTimer); copyTimer = null; }
  closeAll();
});
</script>

<template>
  <TextSpeechPlayer :owner="speechOwner" />
  <Teleport to="body">
    <!-- 划词浮条：mousedown 阻止默认行为，避免按钮按下时选区先被清空。 -->
    <div
      v-if="selection && actions"
      ref="barRef"
      class="selection-bar max-w-[calc(100vw-16px)] flex-wrap"
      :style="barStyle"
      role="toolbar"
      aria-label="划词操作"
      @mousedown.prevent.stop
    >
      <button v-if="actions.lookup" type="button" class="ghost-btn" @click="openLookup">
        <BookOpen :size="13" />查词
      </button>
      <button v-if="actions.collect" type="button" class="ghost-btn" @click="openLookup">
        <BookPlus :size="13" />收词
      </button>
      <button v-if="actions.speak" type="button" class="ghost-btn" @click="speakSelection">
        <Volume2 :size="13" />朗读
      </button>
      <button v-if="actions.translate && translate" type="button" class="ghost-btn" @click="translateSelection">
        <Languages :size="13" />翻译
      </button>
      <button v-if="actions.explain" type="button" class="ghost-btn" @click="ask('explain')">
        <Sparkles :size="13" />解释
      </button>
      <button v-if="actions.followUp" type="button" class="ghost-btn" @click="ask('followUp')">
        <MessageCircleQuestionMark :size="13" />追问
      </button>
      <button v-if="actions.copy" type="button" class="ghost-btn" @click="copySelection">
        <Copy :size="13" />{{ copied ? "已复制" : "复制" }}
      </button>
      <button type="button" class="icon-btn" title="关闭" aria-label="关闭划词浮条" @click="closeSelection">
        <X :size="13" />
      </button>
    </div>

    <!-- 查词与收词：复用笔记页浮窗，根目录固定为知识库根。 -->
    <WordLookupPopover
      v-if="wordLookup"
      :word="wordLookup.word"
      :example="wordLookup.example"
      :x="wordLookup.x"
      :y="wordLookup.y"
      :word-groups="wordGroups"
      default-folder=""
      @added="emit('added', $event)"
      @close="wordLookup = null"
    />

    <!-- 独立翻译浮窗：不打断正在执行的 Agent 任务。 -->
    <section
      v-if="translation"
      ref="panelRef"
      class="modal-panel fixed z-80 max-w-[calc(100vw-24px)] overflow-y-auto p-3.5 text-[12px] shadow-xl"
      :style="panelStyle"
      aria-label="选区翻译"
      @mousedown.stop
    >
      <header class="flex items-start justify-between gap-2">
        <div class="flex min-w-0 items-center gap-1.5">
          <Languages :size="14" class="shrink-0 text-accent-strong" />
          <h3 class="truncate text-[13px] font-semibold text-ink">翻译</h3>
        </div>
        <button type="button" class="icon-btn !size-6 shrink-0" aria-label="关闭翻译" @click="closeTranslation">
          <X :size="13" />
        </button>
      </header>

      <p class="mt-1.5 line-clamp-2 text-[11px] leading-4 text-ink-3">{{ translation.source }}</p>

      <div v-if="translation.loading" class="flex items-center justify-center gap-2 py-6 text-ink-3">
        <LoaderCircle :size="14" class="animate-spin text-accent-strong" />正在翻译…
      </div>
      <div v-else-if="translation.error" class="mt-2.5 space-y-2">
        <p class="text-[11px] text-danger">{{ translation.error }}</p>
        <button type="button" class="ghost-btn border border-hairline" @click="retryTranslation">
          <RefreshCw :size="13" />重试
        </button>
      </div>
      <p v-else class="mt-2.5 max-h-52 overflow-y-auto whitespace-pre-wrap leading-5 text-ink-2">
        {{ translation.result }}
      </p>

      <div v-if="translation.result" class="mt-2.5 flex justify-end border-t border-hairline pt-2">
        <button type="button" class="ghost-btn" @click="copyTranslation">
          <Copy :size="13" />{{ copied ? "已复制" : "复制译文" }}
        </button>
      </div>
    </section>
  </Teleport>
</template>

<style>
::highlight(quailcard-speaking) { background: var(--qc-marker); color: var(--qc-ink); }
</style>
