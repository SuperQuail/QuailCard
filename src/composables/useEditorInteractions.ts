import { ref } from "vue";
import type { EditorView } from "@codemirror/view";
import { openExternalUrl, pickAndImportNoteImage } from "../api/backend";
import type {
  EditorContextMenuRequest,
  EditorFormatAction,
  EditorInsertAction,
} from "../components/editor/EditorContextMenu.vue";
import type { ImageLightboxItem } from "../components/editor/ImageLightbox.vue";
import { normalizeLookupCandidate } from "../domain/dictionaryMeta";
import { clampImageMenuPosition } from "../domain/imageMenu";
import { applyMarkdownFormat, insertMarkdownBlock } from "../editor/markdownCommands";
import { formatImageInsertion } from "../editor/imageTransfer";
import {
  pauseTextSpeech,
  resumeTextSpeech,
  speakSelectedText,
  stopTextSpeech,
  textSpeechState,
} from "../services/textSpeech";
import { resolveError } from "../utils/errorMessage";

/** 编辑器右键菜单估测尺寸，用于贴边钳制保证菜单完整留在视口内。 */
const EDITOR_MENU_SIZE = { width: 196, height: 340 } as const;

/** 编辑器交互组合式函数的依赖注入契约。 */
export interface EditorInteractionsOptions {
  getView: () => EditorView | null;
  getNotePath: () => string;
  isReading: () => boolean;
  isReadOnly: () => boolean;
  onToast: (message: string) => void;
  onCreateCardFromSelection: () => void;
  onOpenWordLookup: (word: string, example: string, x: number, y: number) => void;
}

/**
 * 集中编排编辑器的右键菜单、DeepSeek 选中文本朗读、图片灯箱、文件框插图与外链打开。
 *
 * 原因：避免 EditorPane.vue 同时承担视图装配与各种剪贴板/音频/对话框用例导致单文件膨胀。
 */
export function useEditorInteractions(options: EditorInteractionsOptions) {
  const contextMenu = ref<EditorContextMenuRequest | null>(null);
  const lightboxImage = ref<ImageLightboxItem | null>(null);
  let menuSelectedText = "";
  let menuLookupExample = "";
  let menuPoint = { x: 0, y: 0 };

  /** 提取当前真实选区文字（编辑态取 CodeMirror 选区，阅读态取浏览器 DOM 选区）。 */
  function readCurrentSelectionText(): string {
    const view = options.getView();
    if (!view) return "";
    if (options.isReading() || options.isReadOnly()) {
      return window.getSelection()?.toString() ?? "";
    }
    const { from, to, empty } = view.state.selection.main;
    if (empty) return "";
    return view.state.sliceDoc(from, to);
  }

  /** 右键打开正文菜单；若右键落在已加载图片上由图片菜单接管，此处不再重复打开。 */
  function openContextMenu(event: MouseEvent): void {
    const target = event.target as HTMLElement | null;
    if (target?.closest(".qc-image-preview.is-loaded")) return;
    event.preventDefault();
    const text = readCurrentSelectionText();
    const trimmed = text.trim();
    const lookupWord = trimmed ? normalizeLookupCandidate(trimmed) : null;
    menuSelectedText = text;
    menuLookupExample = trimmed.slice(0, 240);
    menuPoint = { x: event.clientX, y: event.clientY };

    const pos = clampImageMenuPosition(
      event.clientX,
      event.clientY,
      { width: window.innerWidth, height: window.innerHeight },
      EDITOR_MENU_SIZE,
    );
    contextMenu.value = {
      x: pos.x,
      y: pos.y,
      hasSelection: trimmed.length > 0,
      lookupWord,
      readOnly: options.isReadOnly(),
      reading: options.isReading(),
      speaking: textSpeechState.value.status !== "idle",
    };
  }

  /** 关闭正文右键菜单。 */
  function closeContextMenu(): void {
    contextMenu.value = null;
  }

  /** 使用 DeepSeek TTS 朗读指定文本或右键时捕获的选区。 */
  function speakText(text?: string): void {
    const payload = (text ?? menuSelectedText).trim();
    closeContextMenu();
    if (!payload) {
      options.onToast("请先选中要朗读的文字");
      return;
    }
    void speakSelectedText(payload, {
      onNotice: options.onToast,
      onError: options.onToast,
    });
  }

  /** 停止当前 DeepSeek 朗读。 */
  function stopSpeech(): void {
    closeContextMenu();
    stopTextSpeech();
  }

  /** 暂停或继续当前 DeepSeek 朗读。 */
  function toggleSpeechPause(): void {
    if (textSpeechState.value.status === "playing") {
      pauseTextSpeech();
    } else if (textSpeechState.value.status === "paused") {
      void resumeTextSpeech();
    }
  }

  /** 复制选中文本到系统剪贴板。 */
  async function copySelection(): Promise<void> {
    const text = menuSelectedText || readCurrentSelectionText();
    closeContextMenu();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      options.onToast("复制失败，请使用 Ctrl+C");
    }
  }

  /** 剪切编辑态选区文本。 */
  async function cutSelection(): Promise<void> {
    const view = options.getView();
    const text = menuSelectedText || readCurrentSelectionText();
    closeContextMenu();
    if (!view || view.state.readOnly || !text) return;
    try {
      await navigator.clipboard.writeText(text);
      const { from, to } = view.state.selection.main;
      if (from !== to) {
        view.dispatch({ changes: { from, to, insert: "" }, scrollIntoView: true });
      }
      view.focus();
    } catch {
      options.onToast("剪切失败，请使用 Ctrl+X");
    }
  }

  /** 从剪贴板粘贴文本（纯文本模式跳过富文本转换直接写入）。 */
  async function pasteClipboard(): Promise<void> {
    const view = options.getView();
    closeContextMenu();
    if (!view || view.state.readOnly) return;
    try {
      const text = await navigator.clipboard.readText();
      if (!text) return;
      const { from, to } = view.state.selection.main;
      view.dispatch({
        changes: { from, to, insert: text },
        selection: { anchor: from + text.length },
        scrollIntoView: true,
      });
      view.focus();
    } catch {
      options.onToast("无法读取剪贴板，请使用 Ctrl+V");
    }
  }

  /** 执行行内 Markdown 格式化并关闭菜单。 */
  function formatSelection(action: EditorFormatAction): void {
    const view = options.getView();
    closeContextMenu();
    if (!view) return;
    applyMarkdownFormat(view, action);
  }

  /** 弹出系统文件选择框导入本地图片并插入当前光标位置。 */
  async function pickAndInsertImage(): Promise<void> {
    const view = options.getView();
    const notePath = options.getNotePath();
    if (!view || view.state.readOnly || !notePath) return;
    try {
      const imported = await pickAndImportNoteImage(notePath);
      if (!imported || options.getNotePath() !== notePath || view.state.readOnly) return;
      const fileStem = imported.markdownPath.split("/").pop()?.replace(/\.[^.]+$/, "") || "image";
      const md = `![${fileStem}](${imported.markdownPath})`;
      const { from, to } = view.state.selection.main;
      const insert = formatImageInsertion(view.state.doc.toString(), from, to, md);
      view.dispatch({
        changes: { from, to, insert },
        selection: { anchor: from + insert.length },
        scrollIntoView: true,
      });
      view.focus();
    } catch (error) {
      options.onToast(resolveError(error));
    }
  }

  /** 插入块级元素或拉起本地图片选择框。 */
  function insertBlock(action: EditorInsertAction): void {
    const view = options.getView();
    closeContextMenu();
    if (!view) return;
    if (action === "image") {
      void pickAndInsertImage();
      return;
    }
    insertMarkdownBlock(view, action);
  }

  /** 通过右键菜单打开查词浮窗。 */
  function lookupFromMenu(): void {
    const word = contextMenu.value?.lookupWord;
    closeContextMenu();
    if (!word) return;
    options.onOpenWordLookup(word, menuLookupExample, menuPoint.x, menuPoint.y);
  }

  /** 通过右键菜单拆成卡片。 */
  function createCardFromMenu(): void {
    closeContextMenu();
    options.onCreateCardFromSelection();
  }

  /** 通过后端协议白名单打开标准外部链接。 */
  function openExternal(url: string): void {
    void openExternalUrl(url).catch((error) => {
      options.onToast(resolveError(error));
    });
  }

  /** 打开图片灯箱。 */
  function openLightbox(image: ImageLightboxItem): void {
    lightboxImage.value = image;
  }

  /** 关闭图片灯箱。 */
  function closeLightbox(): void {
    lightboxImage.value = null;
  }

  return {
    contextMenu,
    lightboxImage,
    speechState: textSpeechState,
    openContextMenu,
    closeContextMenu,
    speakText,
    stopSpeech,
    toggleSpeechPause,
    copySelection,
    cutSelection,
    pasteClipboard,
    formatSelection,
    insertBlock,
    pickAndInsertImage,
    lookupFromMenu,
    createCardFromMenu,
    openExternal,
    openLightbox,
    closeLightbox,
  };
}
