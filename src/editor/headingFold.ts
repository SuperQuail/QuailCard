import {
  codeFolding,
  foldedRanges,
  foldEffect,
  foldService,
  syntaxTree,
  unfoldEffect,
} from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";

/** 计算某个标题行可折叠的章节区间：从标题行尾一直到下一个同级或更高级标题之前。 */
export function headingFoldRange(state: EditorState, lineStart: number): { from: number; to: number } | null {
  const doc = state.doc;
  const line = doc.lineAt(lineStart);
  const match = /^(#{1,6})\s+/.exec(line.text);
  if (!match) return null;

  // 确认该行确实属于 ATXHeading 而非代码块内的注释 `# comment`。
  const node = syntaxTree(state).resolveInner(line.from, 1);
  let cursor: typeof node | null = node;
  let isHeading = false;
  while (cursor) {
    if (/^ATXHeading[1-6]$/.test(cursor.name)) {
      isHeading = true;
      break;
    }
    cursor = cursor.parent;
  }
  if (!isHeading) return null;

  const level = match[1]!.length;
  let endLine = doc.lines;
  for (let num = line.number + 1; num <= doc.lines; num++) {
    const nextLine = doc.line(num);
    const nextHeading = /^(#{1,6})\s+/.exec(nextLine.text);
    if (nextHeading && nextHeading[1]!.length <= level) {
      endLine = num - 1;
      break;
    }
  }
  while (endLine > line.number && doc.line(endLine).text.trim() === "") {
    endLine--;
  }
  if (endLine <= line.number) return null;
  return { from: line.to, to: doc.line(endLine).to };
}

/** 判断指定区间当前是否处于折叠状态。 */
function isFolded(state: EditorState, from: number, to: number): boolean {
  let found = false;
  foldedRanges(state).between(from, to, (fFrom, fTo) => {
    if (fFrom === from && fTo === to) found = true;
  });
  return found;
}

/** 标题行首折叠小三角：仅在悬停或已折叠时可见，不占用常驻 gutter 宽度。 */
class HeadingFoldWidget extends WidgetType {
  constructor(
    private readonly from: number,
    private readonly to: number,
    private readonly folded: boolean,
  ) {
    super();
  }

  eq(other: HeadingFoldWidget): boolean {
    return other.from === this.from && other.to === this.to && other.folded === this.folded;
  }

  toDOM(view: EditorView): HTMLElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = this.folded ? "qc-heading-fold is-folded" : "qc-heading-fold";
    btn.textContent = this.folded ? "▸" : "▾";
    btn.title = this.folded ? "展开章节" : "折叠章节";
    btn.setAttribute("aria-label", this.folded ? "展开章节" : "折叠章节");
    btn.setAttribute("aria-expanded", String(!this.folded));
    btn.addEventListener("mousedown", (event) => {
      event.preventDefault();
      event.stopPropagation();
      view.dispatch({
        effects: this.folded
          ? unfoldEffect.of({ from: this.from, to: this.to })
          : foldEffect.of({ from: this.from, to: this.to }),
      });
    });
    return btn;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

/** 为所有有子内容的 ATX 标题行首挂折叠切换按钮。 */
function buildFoldButtons(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const doc = state.doc;
  for (let num = 1; num <= doc.lines; num++) {
    const line = doc.line(num);
    if (!line.text.startsWith("#")) continue;
    const range = headingFoldRange(state, line.from);
    if (!range) continue;
    const folded = isFolded(state, range.from, range.to);
    ranges.push(
      Decoration.widget({
        widget: new HeadingFoldWidget(range.from, range.to, folded),
        side: -1,
      }).range(line.from),
    );
  }
  return Decoration.set(ranges, true);
}

/** 章节标题折叠扩展：无常驻侧栏 gutter，在标题行首提供悬停折叠按钮与紧凑折叠省略标识。 */
export function headingFoldExtension(): Extension {
  const service = foldService.of((state, lineStart) => headingFoldRange(state, lineStart));
  const buttons = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildFoldButtons(view.state);
      }

      update(update: ViewUpdate): void {
        const foldChanged = update.transactions.some((tr) =>
          tr.effects.some((ef) => ef.is(foldEffect) || ef.is(unfoldEffect)),
        );
        if (
          update.docChanged
          || update.viewportChanged
          || foldChanged
          || syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildFoldButtons(update.state);
        }
      }
    },
    { decorations: (plugin) => plugin.decorations },
  );

  const theme = EditorView.theme({
    ".qc-heading-fold": {
      display: "inline-flex",
      alignItems: "center",
      justifyContent: "center",
      width: "16px",
      height: "16px",
      marginRight: "4px",
      padding: "0",
      border: "none",
      borderRadius: "3px",
      background: "transparent",
      color: "var(--qc-ink-3)",
      fontSize: "11px",
      cursor: "pointer",
      opacity: "0",
      verticalAlign: "middle",
      transition: "opacity 120ms, background-color 120ms",
    },
    ".cm-line:hover .qc-heading-fold, .qc-heading-fold.is-folded, .qc-heading-fold:focus-visible": {
      opacity: "1",
    },
    ".qc-heading-fold:hover": {
      backgroundColor: "var(--qc-bg-hover)",
      color: "var(--qc-ink)",
    },
    ".cm-foldPlaceholder": {
      marginLeft: "6px",
      padding: "0 6px",
      border: "1px solid var(--qc-hairline)",
      borderRadius: "4px",
      backgroundColor: "var(--qc-bg-side)",
      color: "var(--qc-ink-3)",
      fontFamily: "var(--font-ui)",
      fontSize: "11px",
    },
  });

  return [
    codeFolding({ placeholderText: "…" }),
    service,
    buttons,
    theme,
  ];
}
