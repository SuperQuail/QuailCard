<script setup lang="ts">
import { BookOpen, LoaderCircle, Pause, Play, Sparkles, Square, Volume2, X } from "@lucide/vue";
import NoteToolbar from "./NoteToolbar.vue";
import NoteTabs from "./NoteTabs.vue";
import ImageContextMenu from "./ImageContextMenu.vue";
import EditorContextMenu from "./editor/EditorContextMenu.vue";
import ImageLightbox from "./editor/ImageLightbox.vue";
import WordLookupPopover from "./WordLookupPopover.vue";
import { useEditorInteractions } from "../composables/useEditorInteractions";
import { useEditorTabCache } from "../composables/useEditorTabCache";
import { useImageMenu } from "../composables/useImageMenu";
import { autocompletion } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { Compartment, Transaction } from "@codemirror/state";
import { languages } from "@codemirror/language-data";
import { syntaxHighlighting } from "@codemirror/language";
import { classHighlighter } from "@lezer/highlight";
import { captureCardSource } from "../domain/cardSource";
import { normalizeLookupCandidate } from "../domain/dictionaryMeta";
import { clampSelectionBarPosition } from "../domain/textSelection";
import { clampImageMenuPosition } from "../domain/imageMenu";
import { parentPath } from "../domain/notePaths";
import type { AppendWordGroupResult, CardSelection, NoteCard, NoteSummary } from "../domain/types";
import { codeBlockPreview } from "../editor/codeBlocks";
import { codeBlockTheme } from "../editor/codeBlockTheme";
import { headingFoldExtension } from "../editor/headingFold";
import { inlineTagsExtension, tagCompletionSource } from "../editor/inlineTags";
import { markdownBlocksExtension } from "../editor/markdownBlocks";
import { markdownCalloutExtension } from "../editor/markdownCallouts";
import { markdownCommandsExtension } from "../editor/markdownCommands";
import { markdownFootnotesExtension } from "../editor/markdownFootnotes";
import { markdownExternalLinks } from "../editor/markdownLinks";
import { markdownMathPreview } from "../editor/markdownMath";
import { createMarkdownTablePreview, markdownTableTheme } from "../editor/markdownTables";
import { slashCompletionSource } from "../editor/slashMenu";
import { richHtmlPasteExtension } from "../markdown/htmlToMarkdown";
import { countContentWords } from "../markdown/model";
import { markdownExtensions } from "../markdown/parser";
import { frontmatterExtension } from "../markdown/frontmatterView";
import { EditorView, keymap } from "@codemirror/view";
import { externalNoteUpdate, useEditorReadingMode } from "../composables/useEditorReadingMode";
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { cardAnchorPlugin, cardSourceBadges } from "../editor/cardAnchors";
import { hideMarkersPlugin } from "../editor/hideMarkers";
import { remeasureOnContentResize } from "../editor/contentResize";
import { markdownListGlyphs } from "../editor/markdownLists";
import { markdownHorizontalRules } from "../editor/markdownRules";
import { imageTransferExtension } from "../editor/imageTransfer";
import { markdownImagePreview, type MarkdownImageReference } from "../editor/markdownImages";
import { markdownTheme } from "../editor/markdownTheme";
import { resolveAttachmentDataUrl } from "../services/attachmentService";
import { noteSearchExtension } from "../editor/noteSearch";
import { wikilinkExtension } from "../editor/wikilinks";
import { wikilinkCompletionSource } from "../editor/wikilinkCompletion";
import { splitWikiTarget } from "../markdown/wikilink";
import { resolveLink } from "../domain/links";
import VirtualScrollbar from "./VirtualScrollbar.vue";

/** CodeMirror 真正的滚动容器：容器 div 自己不滚动，滚动几何只能问 .cm-scroller。 */
const editorScroll = ref<HTMLElement | null>(null);

const props = defineProps<{
  notePath: string;
  content: string;
  dark: boolean;
  panelOpen: boolean;
  readOnly?: boolean;
  cards?: NoteCard[];
  tabs?: { path: string; title: string }[];
  tabsBusy?: boolean;
  /** 全部笔记摘要：双链的解析判定与补全候选都来自这里，组件自身不查 store。 */
  linkTargets?: NoteSummary[];
  /** Vault 内全部唯一标签：用于输入 `#` 时自动补全。 */
  tags?: string[];
  /** 可收入生词的单词组列表：由壳层透传，避免编辑器直连 store。 */
  wordGroups?: Array<{ path: string; title: string }>;
}>();

const emit = defineEmits<{
  "card-click": [cardId: string];
  "create-card": [selection: CardSelection];
  "word-collected": [result: AppendWordGroupResult];
  "toggle-panel": [];
  "select-tab": [path: string];
  "close-tab": [path: string];
  "save-content": [notePath: string, content: string];
  /** 点击 [[双链]] 时上抛目标；解析与打开由壳层决定。 */
  "open-link": [target: string];
  /** 点击正文 #标签 或属性栏 tags chip 时上抛标签名，联动左侧标签筛选。 */
  "tag-click": [tag: string];
  /** 视口顶部所在的字符偏移（节流上报），供大纲换算当前高亮项。 */
  "viewport-change": [offset: number];
  /** 光标行列与选区字数（用于底部状态栏展示）。 */
  "editor-metrics": [metrics: { line: number; col: number; selectionCount: number }];
  /** 图片菜单与朗读结果提示：编辑器只上抛文案，提示组件由壳层统一渲染。 */
  toast: [message: string];
}>();

/** 划词浮条：编辑态含拆卡选区，阅读态与编辑态均支持朗读与英文查词。 */
interface SelectionBar {
  selection: CardSelection | null;
  rawText: string;
  lookupWord: string | null;
  example: string;
  x: number;
  y: number;
  /** 上方空间不足时浮条改放到选区下方。 */
  below: boolean;
}

/** 划词查词浮窗状态。 */
interface WordLookupState {
  word: string;
  example: string;
  x: number;
  y: number;
}

const container = ref<HTMLElement | null>(null);
const selectionBar = ref<SelectionBar | null>(null);
const wordLookup = ref<WordLookupState | null>(null);
const editorError = ref("");
const themeCompartment = new Compartment();
const imageCompartment = new Compartment();
const cardsCompartment = new Compartment();
let view: EditorView | null = null;
const readingMode = useEditorReadingMode(() => view, () => Boolean(props.readOnly));
const { reading, source } = readingMode;
// 解构保留 ref：script setup 只解包顶层 ref，嵌套在对象里的 ref 在模板中不会自动解包。
const {
  context: imageMenu, busy: imageMenuBusy, open: openImageMenu, close: closeImageMenu,
  copyImage, saveImage, revealImage,
} = useImageMenu({ showToast: (message) => emit("toast", message) });
const interactions = useEditorInteractions({
  getView: () => view,
  getNotePath: () => props.notePath,
  isReading: () => reading.value,
  isReadOnly: () => Boolean(props.readOnly),
  onToast: (message) => emit("toast", message),
  onCreateCardFromSelection: () => {
    const selected = getSelection();
    if (selected) emit("create-card", selected);
  },
  onOpenWordLookup: (word, example, x, y) => {
    wordLookup.value = { word, example, x, y };
  },
});
const {
  contextMenu, lightboxImage, speechState,
} = interactions;
const tabCache = useEditorTabCache();
let syncingDocument = false;
let editorGeneration = 0;

/** 判断 [[目标]] 是否指向已存在的笔记；#标题 不参与解析。 */
function isLinkResolved(target: string): boolean {
  return resolveLink(splitWikiTarget(target).note, props.notePath, props.linkTargets ?? []) !== null;
}

/**
 * 视口顶部偏移的节流上报：滚动与编辑都会触发，但大纲只需要稳定结果。
 * 同一个定时器内的多次事件合并成一次 emit，避免每帧重算大纲高亮。
 */
let viewportTimer: number | null = null;
/** 排队一次视口上报；已有待发事件时直接复用。 */
function scheduleViewportReport(current: EditorView): void {
  if (viewportTimer !== null) return;
  viewportTimer = window.setTimeout(() => {
    viewportTimer = null;
    if (view === current) {
      emit("viewport-change", current.lineBlockAtHeight(0).from);
    }
  }, 150);
}

/** 滚动到正文内某个字符偏移并把光标放过去（大纲跳转）。 */
function revealPosition(from: number): void {
  if (!view) return;
  const pos = Math.max(0, Math.min(from, view.state.doc.length));
  view.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: "start" }) });
  view.focus();
}

/** 滚动到 1 起始的第 line 行（反链跳转）；行号越界时夹到首末行。 */
function revealLine(line: number): void {
  if (!view) return;
  const doc = view.state.doc;
  revealPosition(doc.line(Math.max(1, Math.min(line, doc.lines))).from);
}

/** 读取 CodeMirror 的真实选区，失焦后仍能用于智能拆卡。 */
function getSelection(): CardSelection | null {
  if (!view || reading.value || props.readOnly || view.state.selection.main.empty) return null;
  const { from, to } = view.state.selection.main;
  return { notePath: props.notePath, source: captureCardSource(view.state.doc.toString(), from, to) };
}

defineExpose({ getSelection, revealPosition, revealLine });

/** 把图片右键坐标钳制进视口后交给菜单用例；菜单如何展示由壳层决定。 */
function handleImageContextMenu(image: MarkdownImageReference, event: MouseEvent): void {
  openImageMenu({
    notePath: props.notePath,
    source: image.source,
    ...clampImageMenuPosition(event.clientX, event.clientY, { width: window.innerWidth, height: window.innerHeight }),
  });
}

/** 上报光标所在行列与选区非空字数，供底栏展示。 */
function reportEditorMetrics(current: EditorView): void {
  const main = current.state.selection.main;
  const line = current.state.doc.lineAt(main.head);
  const selectionCount = main.empty
    ? 0
    : countContentWords(current.state.sliceDoc(main.from, main.to));
  emit("editor-metrics", {
    line: line.number,
    col: main.head - line.from + 1,
    selectionCount,
  });
}

/** 创建 CodeMirror 编辑器实例。 */
function createEditor(): void {
  if (!container.value || view) return;
  const saved = tabCache.take(props.notePath, props.content);
  readingMode.restore(saved?.reading);
  // 每次激活换代，旧图片请求即使切回同一路径也不能继续导入或报告错误。
  const generation = ++editorGeneration;
  const images = [markdownImagePreview(props.notePath, resolveAttachmentDataUrl, {
    onContextMenu: handleImageContextMenu,
    onPreview: interactions.openLightbox,
  }),
    imageTransferExtension(() => generation === editorGeneration ? props.notePath : "",
      (message) => { if (generation === editorGeneration) editorError.value = message; })];
  const state = saved?.state?.update({ effects: imageCompartment.reconfigure([]) }).state
    .update({ effects: imageCompartment.reconfigure(images) }).state;
  view = new EditorView({
    parent: container.value,
    state,
    scrollTo: saved?.scroll?.effect,
    doc: props.content,
    extensions: [
      history(),
      readingMode.extensions(),
      markdownCommandsExtension({
        onToggleReading: readingMode.toggle,
        onToggleSource: readingMode.toggleSource,
      }),
      keymap.of([...defaultKeymap, ...historyKeymap]),
      // 编辑器与显示侧共用同一份自定义语法登记表（公式、高亮、frontmatter、双链）。
      markdown({ base: markdownLanguage, extensions: [...markdownExtensions], codeLanguages: languages }),
      syntaxHighlighting(classHighlighter),
      codeBlockPreview,
      codeBlockTheme,
      createMarkdownTablePreview({
        onOpenWikiLink: (target) => emit("open-link", target),
        onOpenExternalLink: interactions.openExternal,
      }),
      markdownTableTheme,
      markdownMathPreview,
      markdownCalloutExtension(),
      markdownBlocksExtension(),
      markdownExternalLinks(interactions.openExternal),
      inlineTagsExtension((tag) => emit("tag-click", tag)),
      markdownFootnotesExtension(),
      headingFoldExtension(),
      richHtmlPasteExtension(),
      themeCompartment.of(markdownTheme(props.dark)),
      imageCompartment.of(images),
      cardAnchorPlugin((cardId) => emit("card-click", cardId)),
      cardsCompartment.of(cardSourceBadges(props.cards ?? [], (cardId) => emit("card-click", cardId))),
      hideMarkersPlugin,
      markdownListGlyphs,
      markdownHorizontalRules,
      remeasureOnContentResize,
      noteSearchExtension(),
      // 双链的解析状态由 props 提供，自动补全统一合并双链、#标签与行首 / 斜杠菜单。
      wikilinkExtension({ onOpen: (target) => emit("open-link", target), isResolved: isLinkResolved }),
      autocompletion({
        override: [
          wikilinkCompletionSource(() => props.linkTargets ?? []),
          tagCompletionSource(() => props.tags ?? []),
          slashCompletionSource({ onPickImage: () => { void interactions.pickAndInsertImage(); } }),
        ],
        activateOnTyping: true,
      }),
      frontmatterExtension({ onTagClick: (tag) => emit("tag-click", tag) }),
      EditorView.updateListener.of((update) => {
        if (update.view !== view) return;
        readingMode.trackUpdate(update);
        if (update.viewportChanged || update.docChanged) {
          scheduleViewportReport(update.view);
        }
        if (update.selectionSet || update.docChanged) {
          reportEditorMetrics(update.view);
        }
        if (update.docChanged && !syncingDocument) {
          emit("save-content", props.notePath, update.state.doc.toString());
        }
      }),
      EditorView.lineWrapping,
    ],
  });
  // 视图建好才有 .cm-scroller；重建编辑器时这里会重新取一次，浮层不会指向旧节点。
  editorScroll.value = container.value?.querySelector<HTMLElement>(".cm-scroller") ?? null;
  if (saved?.state) { refreshConfiguration(); readingMode.refresh(); }
  tabCache.restoreScroll(view, saved);
  reportEditorMetrics(view);
}

/** 判断选区是否发生在编辑器内部。 */
function selectionInsideEditor(): boolean {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0 || !container.value) {
    return false;
  }
  const range = selection.getRangeAt(0);
  return container.value.contains(range.commonAncestorContainer);
}

/** 从选区所在行提取简洁上下文例句，去掉常见 Markdown 标记并限长。 */
function extractExampleSentence(doc: string, from: number, to: number): string {
  const lineStart = doc.lastIndexOf("\n", Math.max(0, from - 1)) + 1;
  const lineEndIndex = doc.indexOf("\n", to);
  const lineEnd = lineEndIndex === -1 ? doc.length : lineEndIndex;
  return doc
    .slice(lineStart, lineEnd)
    .replace(/^[#>*\-\s]+/, "")
    .replace(/[`*_~]/g, "")
    .trim()
    .slice(0, 240);
}

/** 读取当前选区的文本与位置；阅读模式下划选文字可唤起朗读或英文查词浮条。 */
function captureSelection(): SelectionBar | null {
  if (!view) return null;
  if (reading.value || props.readOnly) {
    const domSelection = window.getSelection();
    if (!domSelection || domSelection.isCollapsed || domSelection.rangeCount === 0) return null;
    const rawText = domSelection.toString();
    if (!rawText.trim()) return null;
    const lookupWord = normalizeLookupCandidate(rawText);
    const rect = domSelection.getRangeAt(0).getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return null;
    const containerText = domSelection.anchorNode?.textContent?.trim().slice(0, 240) ?? "";
    // 定位与笔记页、Agent 侧共用同一纯函数，避免两处各自夹取导致手感漂移。
    const placement = clampSelectionBarPosition(rect, { width: window.innerWidth, height: window.innerHeight });
    return {
      selection: null,
      rawText,
      lookupWord,
      example: lookupWord && containerText.length > lookupWord.length ? containerText : "",
      x: placement.x,
      y: placement.y,
      below: placement.below,
    };
  }
  const { from, to, empty } = view.state.selection.main;
  if (empty) return null;
  const fullText = view.state.doc.toString();
  const source = captureCardSource(fullText, from, to);
  const rect = view.coordsAtPos(from) ?? view.coordsAtPos(to);
  if (!source.excerpt.trim() || !rect) return null;
  const lookupWord = normalizeLookupCandidate(source.excerpt);
  const placement = clampSelectionBarPosition(rect, { width: window.innerWidth, height: window.innerHeight });
  return {
    selection: { notePath: props.notePath, source },
    rawText: source.excerpt,
    lookupWord,
    example: lookupWord ? extractExampleSentence(fullText, from, to) : "",
    x: placement.x,
    y: placement.y,
    below: placement.below,
  };
}

/** 从划词浮条直接触发 DeepSeek 朗读并收起浮条。 */
function speakFromSelectionBar(): void {
  const text = selectionBar.value?.rawText;
  selectionBar.value = null;
  if (text) interactions.speakText(text);
}

/** 键盘选词抬起（Shift+方向键 / Ctrl+A）也同步展示划词浮条。 */
function handleSelectionKeyup(event: KeyboardEvent): void {
  if (event.shiftKey || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a")) {
    handleSelectionEnd();
  }
}

/** 鼠标抬起时检测划词，显示拆卡或查词浮条。 */
function handleSelectionEnd(): void {
  if (selectionInsideEditor()) {
    selectionBar.value = captureSelection();
  } else if (!window.getSelection()?.toString().trim()) {
    selectionBar.value = null;
  }
}

/** 提交划词拆卡并清除选区。 */
function createCardFromSelection(): void {
  if (selectionBar.value?.selection) {
    emit("create-card", selectionBar.value.selection);
  }
  selectionBar.value = null;
  window.getSelection()?.removeAllRanges();
}

/** 打开划词查词浮窗，展示 ECDICT 释义与一键收入单词组。 */
function openWordLookup(): void {
  const bar = selectionBar.value;
  if (!bar?.lookupWord) return;
  wordLookup.value = { word: bar.lookupWord, example: bar.example, x: bar.x, y: bar.y };
  selectionBar.value = null;
}

/** 全局事件：Esc 或点击空白处收起浮条。 */
function handleGlobalEvent(event: Event): void {
  if (event instanceof KeyboardEvent && event.key === "Escape") {
    selectionBar.value = null;
    return;
  }
  if (event instanceof MouseEvent && selectionBar.value) {
    window.setTimeout(() => {
      if (!window.getSelection()?.toString().trim()) {
        selectionBar.value = null;
      }
    }, 0);
  }
}

/** 恢复缓存也必须使用当前主题与卡片，不能沿用非活跃时的配置。 */
function refreshConfiguration(): void {
  view?.dispatch({ effects: [
    themeCompartment.reconfigure(markdownTheme(props.dark)),
    cardsCompartment.reconfigure(cardSourceBadges(props.cards ?? [], (cardId) => emit("card-click", cardId))),
  ] });
}
watch(() => [props.dark, props.cards], refreshConfiguration);

/** 草稿由保存服务保护；接受已确认的外部内容，同时防止同步事务再次触发保存。 */
watch(
  () => [props.notePath, props.content] as const,
  ([notePath, content], [previousNotePath]) => {
    if (!view) return;
    if (notePath !== previousNotePath) {
      editorError.value = "";
      selectionBar.value = null;
      wordLookup.value = null;
      interactions.closeContextMenu();
      interactions.closeLightbox();
      interactions.stopSpeech();
      tabCache.save(previousNotePath, view, readingMode.snapshot());
      if (props.tabs) tabCache.retain(props.tabs.map((tab) => tab.path));
      view.destroy();
      view = null;
      createEditor();
      return;
    }
    if (content !== view.state.doc.toString()) {
      syncingDocument = true;
      try {
        view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content },
          annotations: [externalNoteUpdate.of(true), Transaction.addToHistory.of(false)] });
      } finally { syncingDocument = false; }
    }
  },
);

/** 改名时冻结输入，防止清空保存队列后又产生旧路径写入。 */
watch(() => props.readOnly, () => readingMode.refresh());

/** 阅读时不沿用隐藏的编辑选区，避免误拆卡。 */
watch(reading, () => { selectionBar.value = null; });

/** 关闭、删除及改名立即淘汰非活跃缓存；活跃项在离开时再次核验。 */
watch(() => props.tabs?.map((tab) => tab.path), (paths) => { if (paths) tabCache.retain(paths); });

onMounted(() => {
  createEditor();
  window.addEventListener("mouseup", handleSelectionEnd);
  window.addEventListener("keyup", handleSelectionKeyup);
  window.addEventListener("mousedown", handleGlobalEvent);
  window.addEventListener("keydown", handleGlobalEvent);
});

onBeforeUnmount(() => {
  if (viewportTimer !== null) { window.clearTimeout(viewportTimer); viewportTimer = null; }
  window.removeEventListener("mouseup", handleSelectionEnd);
  window.removeEventListener("keyup", handleSelectionKeyup);
  window.removeEventListener("mousedown", handleGlobalEvent);
  window.removeEventListener("keydown", handleGlobalEvent);
  interactions.stopSpeech();
  view?.destroy();
  view = null;
  tabCache.clear();
  editorGeneration++;
});
</script>

<template>
  <div class="editor-pane relative flex h-full min-h-0 flex-col overflow-hidden" :class="{ 'has-tabs': tabs?.length }">
    <!-- 标签和操作共用一排，不重复保留空工具栏。 -->
    <NoteTabs v-if="tabs?.length" :tabs="tabs" :active-path="notePath" :busy="tabsBusy" @select="emit('select-tab', $event)" @close="emit('close-tab', $event)">
      <template #actions>
        <NoteToolbar inline :note-path="notePath" :panel-open="panelOpen" :editor-error="editorError" :reading="reading" :source="source" source-enabled @toggle-reading="readingMode.toggle" @toggle-source="readingMode.toggleSource" @toggle-panel="emit('toggle-panel')" />
      </template>
    </NoteTabs>
    <NoteToolbar v-else :note-path="notePath" :panel-open="panelOpen" :editor-error="editorError" :reading="reading" :source="source" source-enabled @toggle-reading="readingMode.toggle" @toggle-source="readingMode.toggleSource" @toggle-panel="emit('toggle-panel')" />

    <!-- CodeMirror 编辑器：单一实例，行内即时渲染。三层盒子同尺寸，浮层与编辑器同壳即同坐标系。 -->
    <div class="relative flex min-h-0 flex-1" @contextmenu="interactions.openContextMenu">
    <div ref="container" class="min-h-0 min-w-0 flex-1" :id="tabs?.length ? 'note-editor-content' : undefined" :role="tabs?.length ? 'tabpanel' : undefined" :aria-labelledby="tabs?.length ? 'note-tab-' + encodeURIComponent(notePath) : undefined" />

    <VirtualScrollbar :target="editorScroll" />
    <!-- 宽表格、长代码行与图片会让编辑器横向溢出，横向同样用浮层表达，不留原生条。 -->
    <VirtualScrollbar :target="editorScroll" orientation="horizontal" />

    <!-- DeepSeek 选中文本朗读控制胶囊：仅在合成或朗读期间显示，不打扰日常阅读。 -->
    <div v-if="speechState.status !== 'idle'" class="speech-pill" aria-live="polite">
      <LoaderCircle v-if="speechState.status === 'loading'" :size="13" class="animate-spin text-accent-strong" />
      <Volume2 v-else :size="13" class="text-accent-strong" />
      <span class="text-[11px] text-ink-2">
        {{ speechState.status === 'loading' ? '正在合成语音…' : speechState.status === 'paused' ? '朗读已暂停' : 'DeepSeek 朗读中' }}
        <template v-if="speechState.totalChunks > 1">（{{ speechState.currentIndex }}/{{ speechState.totalChunks }}）</template>
      </span>
      <button
        v-if="speechState.status === 'playing' || speechState.status === 'paused'"
        type="button"
        class="icon-btn !h-6 !w-6"
        :title="speechState.status === 'playing' ? '暂停朗读' : '继续朗读'"
        :aria-label="speechState.status === 'playing' ? '暂停朗读' : '继续朗读'"
        @click="interactions.toggleSpeechPause()"
      >
        <Pause v-if="speechState.status === 'playing'" :size="12" />
        <Play v-else :size="12" />
      </button>
      <button
        type="button"
        class="icon-btn !h-6 !w-6"
        title="停止朗读"
        aria-label="停止朗读"
        @click="interactions.stopSpeech()"
      >
        <Square :size="11" />
      </button>
    </div>
    </div>

    <!-- 划词浮条：支持拆卡、DeepSeek 朗读与英文划词查词 -->
    <div
      v-if="selectionBar"
      class="selection-bar"
      :style="{ left: `${selectionBar.x}px`, top: `${selectionBar.y}px`, transform: selectionBar.below ? 'translate(-50%, 0)' : 'translate(-50%, -100%)' }"
    >
      <button v-if="selectionBar.selection" type="button" class="ghost-btn !text-accent-strong" @click="createCardFromSelection">
        <Sparkles :size="13" />拆成卡片
      </button>
      <button type="button" class="ghost-btn" title="调用 DeepSeek 朗读选中文字" @click="speakFromSelectionBar">
        <Volume2 :size="13" />朗读
      </button>
      <button v-if="selectionBar.lookupWord" type="button" class="ghost-btn" @click="openWordLookup">
        <BookOpen :size="13" />查词
      </button>
      <button type="button" class="icon-btn" title="关闭" @click="selectionBar = null">
        <X :size="13" />
      </button>
    </div>

    <!-- 划词查词与一键收入单词组浮窗 -->
    <WordLookupPopover
      v-if="wordLookup"
      :word="wordLookup.word"
      :example="wordLookup.example"
      :x="wordLookup.x"
      :y="wordLookup.y"
      :word-groups="wordGroups ?? []"
      :default-folder="parentPath(notePath)"
      @added="emit('word-collected', $event)"
      @close="wordLookup = null"
    />

    <!-- 正文自定义右键菜单：覆盖 DeepSeek 朗读、剪贴板、格式与块插入。 -->
    <EditorContextMenu
      v-if="contextMenu"
      :request="contextMenu"
      @speak="interactions.speakText()"
      @stop-speak="interactions.stopSpeech()"
      @copy="void interactions.copySelection()"
      @cut="void interactions.cutSelection()"
      @paste="void interactions.pasteClipboard()"
      @paste-plain="void interactions.pasteClipboard()"
      @create-card="interactions.createCardFromMenu()"
      @lookup-word="interactions.lookupFromMenu()"
      @format="interactions.formatSelection($event)"
      @insert="interactions.insertBlock($event)"
      @close="interactions.closeContextMenu()"
    />

    <!-- 图片右键菜单自带 Teleport，放在编辑器壳层内即可，不参与布局。 -->
    <ImageContextMenu
      v-if="imageMenu"
      :request="imageMenu"
      :busy="imageMenuBusy"
      @copy="void copyImage()"
      @save="void saveImage()"
      @reveal="void revealImage()"
      @close="closeImageMenu"
    />

    <!-- 图片灯箱放大查看器 -->
    <ImageLightbox
      v-if="lightboxImage"
      :image="lightboxImage"
      @close="interactions.closeLightbox()"
    />
  </div>
</template>

<style scoped>
.editor-pane { container-type: inline-size; }
/* 无标签时工具栏图标绝对定位在右上角，查找面板要给它们让出宽度，否则关闭按钮会被压住。 */
.editor-pane:not(.has-tabs) :deep(.cm-search) { padding-right: 88px; }
/* 内容区较窄时为按钮留右侧空隙，不额外增加顶部空行，也不遮挡文字。 */
@container (max-width: 1360px) {
  .editor-pane:not(.has-tabs) :deep(.cm-content) { padding-right: 88px; }
}
</style>
