import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { indentWithTab } from "@codemirror/commands";
import { EditorSelection, type Extension } from "@codemirror/state";
import { EditorView, keymap, type KeyBinding } from "@codemirror/view";
import type { EditorFormatAction, EditorInsertAction } from "../components/editor/EditorContextMenu.vue";

/** 支持行内对称包裹的格式标记表。 */
const WRAP_TOKENS: Record<Exclude<EditorFormatAction, "link">, string> = {
  bold: "**",
  italic: "*",
  highlight: "==",
  code: "`",
  strike: "~~",
};

/** 选中文字后按单个对称符号时直接包裹选区，避免误覆盖已选内容。 */
const AUTO_WRAP_PAIRS: Record<string, [string, string]> = {
  "*": ["*", "*"],
  "_": ["_", "_"],
  "`": ["`", "`"],
  "~": ["~", "~"],
  "=": ["=", "="],
  "$": ["$", "$"],
  "[": ["[", "]"],
  "(": ["(", ")"],
};

/**
 * 切换选中文本的行内 Markdown 格式；若选区已包裹相同标记则反包裹。
 * 无选区时插入一对标记并将光标置于中间，便于连续输入。
 */
export function applyMarkdownFormat(view: EditorView, action: EditorFormatAction): boolean {
  if (view.state.readOnly) return false;
  if (action === "link") {
    return applyMarkdownLink(view);
  }
  const token = WRAP_TOKENS[action];
  const { from, to } = view.state.selection.main;
  const selected = view.state.sliceDoc(from, to);
  const len = token.length;

  // 若选区外侧紧贴同一标记，则执行取消格式。
  if (from >= len && to + len <= view.state.doc.length) {
    const before = view.state.sliceDoc(from - len, from);
    const after = view.state.sliceDoc(to, to + len);
    if (before === token && after === token) {
      view.dispatch({
        changes: [
          { from: from - len, to: from, insert: "" },
          { from: to, to: to + len, insert: "" },
        ],
        selection: EditorSelection.range(from - len, to - len),
        scrollIntoView: true,
      });
      view.focus();
      return true;
    }
  }

  // 若选区自身包含首尾相同标记，也支持直接剥除。
  if (selected.length >= len * 2 && selected.startsWith(token) && selected.endsWith(token)) {
    const inner = selected.slice(len, selected.length - len);
    view.dispatch({
      changes: { from, to, insert: inner },
      selection: EditorSelection.range(from, from + inner.length),
      scrollIntoView: true,
    });
    view.focus();
    return true;
  }

  const insert = `${token}${selected}${token}`;
  view.dispatch({
    changes: { from, to, insert },
    selection: selected
      ? EditorSelection.range(from + len, from + len + selected.length)
      : EditorSelection.cursor(from + len),
    scrollIntoView: true,
  });
  view.focus();
  return true;
}

/** 将选中文本包装为 Markdown 链接并把光标放到 URL 占位处。 */
function applyMarkdownLink(view: EditorView): boolean {
  const { from, to } = view.state.selection.main;
  const selected = view.state.sliceDoc(from, to);
  const label = selected || "链接文字";
  const insert = `[${label}](https://)`;
  const urlStart = from + label.length + 3;
  const urlEnd = from + insert.length - 1;
  view.dispatch({
    changes: { from, to, insert },
    selection: EditorSelection.range(urlStart, urlEnd),
    scrollIntoView: true,
  });
  view.focus();
  return true;
}

/** 切换当前行的 ATX 标题级别；已是同一级别时取消标题回到普通段落。 */
export function toggleHeadingLevel(view: EditorView, level: 1 | 2 | 3 | 4 | 5 | 6): boolean {
  if (view.state.readOnly) return false;
  const line = view.state.doc.lineAt(view.state.selection.main.head);
  const match = /^(#{1,6})\s+/.exec(line.text);
  const targetPrefix = `${"#".repeat(level)} `;
  if (match && match[1]!.length === level) {
    view.dispatch({
      changes: { from: line.from, to: line.from + match[0].length, insert: "" },
      scrollIntoView: true,
    });
    view.focus();
    return true;
  }
  const replaceTo = match ? line.from + match[0].length : line.from;
  view.dispatch({
    changes: { from: line.from, to: replaceTo, insert: targetPrefix },
    selection: EditorSelection.cursor(line.from + targetPrefix.length + (line.to - replaceTo)),
    scrollIntoView: true,
  });
  view.focus();
  return true;
}

/** 块级片段模板：插入后把光标准确落到第一个可填写区域。 */
const BLOCK_SNIPPETS: Record<Exclude<EditorInsertAction, "image">, { text: string; cursorOffset: number }> = {
  table: {
    text: "| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |",
    cursorOffset: 2,
  },
  codeblock: {
    text: "```\n\n```",
    cursorOffset: 3,
  },
  math: {
    text: "$$\n\n$$",
    cursorOffset: 3,
  },
  callout: {
    text: "> [!tip] 提示\n> ",
    cursorOffset: 14,
  },
  task: {
    text: "- [ ] ",
    cursorOffset: 6,
  },
  hr: {
    text: "---\n",
    cursorOffset: 4,
  },
};

/** 在当前光标位置安全插入块级 Markdown 片段，自动补齐前后换行避免粘连正文。 */
export function insertMarkdownBlock(view: EditorView, action: Exclude<EditorInsertAction, "image">): boolean {
  if (view.state.readOnly) return false;
  const snippet = BLOCK_SNIPPETS[action];
  const { from, to } = view.state.selection.main;
  const doc = view.state.doc.toString();
  const prefix = from > 0 && doc[from - 1] !== "\n" ? "\n" : "";
  const suffix = to < doc.length && doc[to] !== "\n" ? "\n" : "";
  const insert = `${prefix}${snippet.text}${suffix}`;
  const anchor = from + prefix.length + Math.min(snippet.cursorOffset, snippet.text.length);
  view.dispatch({
    changes: { from, to, insert },
    selection: EditorSelection.cursor(anchor),
    scrollIntoView: true,
  });
  view.focus();
  return true;
}

/** 编辑器快捷命令扩展的回调注入点。 */
export interface MarkdownCommandsOptions {
  onToggleReading?: () => void;
  onToggleSource?: () => void;
}

/**
 * Markdown 快捷编辑与输入辅助扩展：
 * - Tab / Shift+Tab 缩进列表与代码块；
 * - 括号/引号自动成对 + 选中文本按符号自动包裹；
 * - Ctrl/Cmd+B/I/E、Ctrl/Cmd+Shift+X/H、Ctrl/Cmd+1~6 与视图模式快捷键。
 */
export function markdownCommandsExtension(options: MarkdownCommandsOptions = {}): Extension {
  const bindings: KeyBinding[] = [
    indentWithTab,
    { key: "Mod-b", run: (view) => applyMarkdownFormat(view, "bold") },
    { key: "Mod-i", run: (view) => applyMarkdownFormat(view, "italic") },
    { key: "Mod-e", run: (view) => applyMarkdownFormat(view, "code") },
    { key: "Mod-Shift-x", run: (view) => applyMarkdownFormat(view, "strike") },
    { key: "Mod-Shift-h", run: (view) => applyMarkdownFormat(view, "highlight") },
    { key: "Mod-Shift-l", run: (view) => applyMarkdownFormat(view, "link") },
    { key: "Mod-1", run: (view) => toggleHeadingLevel(view, 1) },
    { key: "Mod-2", run: (view) => toggleHeadingLevel(view, 2) },
    { key: "Mod-3", run: (view) => toggleHeadingLevel(view, 3) },
    { key: "Mod-4", run: (view) => toggleHeadingLevel(view, 4) },
    { key: "Mod-5", run: (view) => toggleHeadingLevel(view, 5) },
    { key: "Mod-6", run: (view) => toggleHeadingLevel(view, 6) },
    {
      key: "Mod-Shift-m",
      run: () => {
        options.onToggleReading?.();
        return Boolean(options.onToggleReading);
      },
    },
    {
      key: "Mod-Shift-/",
      run: () => {
        options.onToggleSource?.();
        return Boolean(options.onToggleSource);
      },
    },
  ];

  const selectionAutoWrap = EditorView.inputHandler.of((view, from, to, text) => {
    if (view.state.readOnly || from === to) return false;
    const pair = AUTO_WRAP_PAIRS[text];
    if (!pair) return false;
    const selected = view.state.sliceDoc(from, to);
    view.dispatch({
      changes: { from, to, insert: `${pair[0]}${selected}${pair[1]}` },
      selection: EditorSelection.range(from + pair[0].length, from + pair[0].length + selected.length),
    });
    return true;
  });

  return [
    closeBrackets(),
    selectionAutoWrap,
    keymap.of([...bindings, ...closeBracketsKeymap]),
  ];
}
