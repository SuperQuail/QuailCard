import { syntaxTree } from "@codemirror/language";
import { StateField, type EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, keymap, WidgetType, type DecorationSet } from "@codemirror/view";
import katex from "katex";
import { HIGHLIGHT } from "../markdown/highlight";
import { DISPLAY_MATH, INLINE_MATH, mathSource } from "../markdown/math";
import { WIKILINK, wikiLinkDisplayText, wikiLinkSpan } from "../markdown/wikilink";
import { isExternalHref } from "./markdownLinks";
import { PREVIEW_MARK_NODES } from "./markdownMarks";
import { focusSourceOnClick } from "./sourceOnClick";
import { readingMode, readingModeChanged, sourceSelectionTouches } from "./readingMode";

type Node = ReturnType<typeof syntaxTree>["topNode"];
const inlineTags: Record<string, string> = {
  StrongEmphasis: "strong",
  Emphasis: "em",
  InlineCode: "code",
  Strikethrough: "s",
  [HIGHLIGHT]: "mark",
};

/** 表格预览内交互回调：双链与标准外链点击均交给宿主处理。 */
export interface MarkdownTableOptions {
  onOpenWikiLink?: (target: string) => void;
  onOpenExternalLink?: (url: string) => void;
}

/** 从 Link / Autolink 节点中提取外部 URL。 */
function tableLinkUrl(node: Node, state: EditorState): string | null {
  const url = node.getChild("URL");
  if (url) return state.doc.sliceString(url.from, url.to).trim();
  if (node.name === "Autolink") return state.doc.sliceString(node.from, node.to).replace(/^<|>$/g, "").trim();
  return null;
}

/** 根据语法节点生成安全的行内内容：支持公式、双链、外链与荧光高亮，HTML 始终作为文本展示。 */
function appendInline(
  parent: HTMLElement,
  node: Node,
  state: EditorState,
  options: MarkdownTableOptions,
): void {
  let position = node.from;
  for (let child = node.firstChild; child; child = child.nextSibling) {
    parent.append(document.createTextNode(state.doc.sliceString(position, child.from)));
    if (child.name === INLINE_MATH || child.name === DISPLAY_MATH) {
      const tex = mathSource(child, state.doc.toString());
      const mathEl = parent.appendChild(document.createElement("span"));
      mathEl.className = "qc-math";
      mathEl.title = tex;
      try {
        katex.render(tex, mathEl, { displayMode: false, throwOnError: false });
      } catch {
        mathEl.textContent = tex;
      }
    } else if (child.name === WIKILINK) {
      const span = wikiLinkSpan(child, state.doc.toString());
      const link = parent.appendChild(document.createElement("span"));
      link.className = "qc-wikilink-preview";
      link.textContent = wikiLinkDisplayText(span);
      link.title = span.target;
      if (options.onOpenWikiLink) {
        link.addEventListener("click", (event) => {
          event.preventDefault();
          event.stopPropagation();
          options.onOpenWikiLink?.(span.target);
        });
      }
    } else if (child.name === "Link" || child.name === "Autolink") {
      const href = tableLinkUrl(child, state);
      const link = parent.appendChild(document.createElement("span"));
      link.className = "qc-md-link";
      if (child.name === "Autolink" && href) {
        link.textContent = href;
      } else {
        appendInline(link, child, state, options);
      }
      if (href && isExternalHref(href) && options.onOpenExternalLink) {
        link.style.cursor = "pointer";
        link.title = `打开链接：${href}`;
        link.addEventListener("click", (event) => {
          event.preventDefault();
          event.stopPropagation();
          options.onOpenExternalLink?.(href);
        });
      }
    } else if (!PREVIEW_MARK_NODES.has(child.name)) {
      const tag = inlineTags[child.name];
      const target = tag ? parent.appendChild(document.createElement(tag)) : parent;
      if (child.name === HIGHLIGHT) target.className = "qc-md-highlight";
      appendInline(target, child, state, options);
    }
    position = child.to;
  }
  // 只还原表格必需的竖线转义，其余反斜杠（含 LaTeX 命令）逐字保留。
  parent.append(document.createTextNode(state.doc.sliceString(position, node.to).replace(/\\\|/g, "|")));
}

/** 表格只替换显示，点击单元格将光标放回对应源码，绝不改写笔记。 */
class TableWidget extends WidgetType {
  /** 保存原始语法节点，以便使用真实单元格边界和转义规则。 */
  constructor(
    private readonly node: Node,
    private readonly state: EditorState,
    private readonly options: MarkdownTableOptions,
  ) { super(); }

  /** 内容、位置或模式变化后重建，避免旧 DOM 保留错误的点击位置和编辑入口。 */
  eq(other: TableWidget): boolean {
    return this.node.from === other.node.from && this.node.to === other.node.to && this.state.doc === other.state.doc
      && !readingModeChanged(this.state, other.state);
  }

  /** 使用原生表格语义与主题配色，并保留表头定义的列对齐。 */
  toDOM(view: EditorView): HTMLElement {
    const wrapper = document.createElement("div");
    wrapper.className = "qc-table-preview";
    const table = wrapper.appendChild(document.createElement("table"));
    const header = this.node.getChild("TableHeader")!;
    const delimiter = this.node.getChild("TableDelimiter")!;
    const alignments = this.state.doc.sliceString(delimiter.from, delimiter.to).trim()
      .replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => {
        const value = cell.trim();
        return value.endsWith(":") ? (value.startsWith(":") ? "center" : "right") : "left";
      });
    const columnCount = header.getChildren("TableCell").length;
    const head = table.appendChild(document.createElement("thead"));
    const body = table.appendChild(document.createElement("tbody"));
    for (const row of [header, ...this.node.getChildren("TableRow")]) {
      const tr = (row === header ? head : body).appendChild(document.createElement("tr"));
      const cells = row.getChildren("TableCell");
      for (let index = 0; index < columnCount; index++) {
        const cell = cells[index];
        const td = tr.appendChild(document.createElement(row === header ? "th" : "td"));
        td.style.textAlign = alignments[index] ?? "left";
        if (cell) appendInline(td, cell, this.state, this.options);
        // 阅读单元格只保留语义内容，不进入 Tab 顺序，也不挂编辑提示与事件。
        if (this.state.facet(readingMode)) continue;
        td.tabIndex = 0;
        td.title = "点击编辑此单元格";
        /** 点击和键盘激活都回到源码，由编辑器维护撤销与保存。 */
        const edit = (): void => {
          if (view.state.facet(readingMode)) return;
          view.dispatch({ selection: { anchor: cell?.from ?? row.to }, scrollIntoView: true });
          view.focus();
        };
        td.addEventListener("click", edit);
        td.addEventListener("keydown", (event) => {
          if (event.key === "Enter" || event.key === " ") { event.preventDefault(); edit(); }
        });
      }
    }
    // 单元格自己处理点击，边框与留白等其余区域回到表格源码。
    focusSourceOnClick(wrapper, view, () => this.node.from, (target) => Boolean(target.closest("td, th")));
    return wrapper;
  }

  /** 预览的交互由单元格处理，避免编辑器误算被替换区域的位置。 */
  ignoreEvent(): boolean { return true; }
}

/** 选区碰到表格时显示源码，其余表格由块级装饰渲染。 */
function tableDecorations(state: EditorState, options: MarkdownTableOptions): DecorationSet {
  const ranges = [];
  const cursor = syntaxTree(state).cursor();
  do {
    if (cursor.name !== "Table") continue;
    const node = cursor.node;
    if (sourceSelectionTouches(state, node.from, node.to)) continue;
    ranges.push(Decoration.replace({ widget: new TableWidget(node, state, options), block: true }).range(node.from, node.to));
  } while (cursor.next());
  return Decoration.set(ranges, true);
}

/** 在表格源码编辑态下用 Tab / Shift+Tab 在相邻单元格间跳转。 */
function jumpTableCell(view: EditorView, direction: 1 | -1): boolean {
  if (view.state.readOnly) return false;
  const pos = view.state.selection.main.head;
  let node: Node | null = syntaxTree(view.state).resolveInner(pos, -1);
  while (node && node.name !== "Table") node = node.parent;
  if (!node) return false;
  const cells: Array<{ from: number; to: number }> = [];
  const rows = [node.getChild("TableHeader"), ...node.getChildren("TableRow")].filter(Boolean) as Node[];
  for (const row of rows) {
    for (const cell of row.getChildren("TableCell")) {
      cells.push({ from: cell.from, to: cell.to });
    }
  }
  if (cells.length === 0) return false;
  const currentIndex = cells.findIndex((cell) => pos >= cell.from && pos <= cell.to);
  const nextIndex = currentIndex < 0
    ? (direction > 0 ? 0 : cells.length - 1)
    : (currentIndex + direction + cells.length) % cells.length;
  const target = cells[nextIndex]!;
  view.dispatch({ selection: { anchor: target.from, head: target.to }, scrollIntoView: true });
  return true;
}

/** 创建带双链/外链回调与 Tab 单元格跳转能力的表格预览扩展。 */
export function createMarkdownTablePreview(options: MarkdownTableOptions = {}): Extension {
  const field = StateField.define<DecorationSet>({
    create: (state) => tableDecorations(state, options),
    update(value, transaction) {
      return transaction.docChanged || transaction.selection
        || readingModeChanged(transaction.startState, transaction.state)
        || syntaxTree(transaction.startState) !== syntaxTree(transaction.state)
        ? tableDecorations(transaction.state, options)
        : value;
    },
    provide: (stateField) => EditorView.decorations.from(stateField),
  });
  const navKeymap = keymap.of([
    { key: "Tab", run: (view) => jumpTableCell(view, 1) },
    { key: "Shift-Tab", run: (view) => jumpTableCell(view, -1) },
  ]);
  return [field, navKeymap];
}

/** 默认表格预览扩展（保持既有无参用法与测试完全兼容）。 */
export const markdownTablePreview = createMarkdownTablePreview();

/** 表格复用现有阅读主题，宽内容在表格内部滚动。 */
export const markdownTableTheme = EditorView.theme({
  ".qc-table-preview": { margin: "12px 0", maxWidth: "100%", overflowX: "auto" },
  ".qc-table-preview table": { width: "100%", borderCollapse: "collapse", lineHeight: "1.65" },
  ".qc-table-preview th, .qc-table-preview td": { border: "1px solid var(--qc-hairline)", padding: "8px 12px", minWidth: "80px", verticalAlign: "top" },
  ".qc-table-preview th": { backgroundColor: "var(--qc-code-bg)", fontWeight: "600" },
  ".qc-table-preview code": { fontFamily: "var(--font-mono)", backgroundColor: "var(--qc-code-bg)", fontSize: "0.9em" },
  ".qc-table-preview :focus-visible": { outline: "2px solid var(--qc-accent)", outlineOffset: "-2px" },
});
