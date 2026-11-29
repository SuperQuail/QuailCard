import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { readingModeChanged, sourceSelectionTouches } from "./readingMode";

const SKIPPED_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "Frontmatter"]);
const DEF_LINE_RE = /^\[\^([^\]\s]+)\]:\s*(.*)$/;
const REF_RE = /\[\^([^\]\s]+)\]/g;

/** 文档中的脚注定义集合与引用列表。 */
export interface FootnoteIndex {
  definitions: Map<string, { from: number; to: number; text: string }>;
  references: Array<{ id: string; from: number; to: number }>;
}

/** 判断位置是否处于代码或 frontmatter 内。 */
function insideCode(state: EditorState, pos: number): boolean {
  let node: ReturnType<typeof syntaxTree>["topNode"] | null = syntaxTree(state).resolveInner(pos, 1);
  while (node) {
    if (SKIPPED_NODES.has(node.name)) return true;
    node = node.parent;
  }
  return false;
}

/** 扫描文档内的脚注定义（`[^id]: 说明`）与正文引用（`[^id]`）。 */
export function collectFootnotes(state: EditorState): FootnoteIndex {
  const definitions = new Map<string, { from: number; to: number; text: string }>();
  const references: Array<{ id: string; from: number; to: number }> = [];
  const doc = state.doc;

  for (let lineNum = 1; lineNum <= doc.lines; lineNum++) {
    const line = doc.line(lineNum);
    if (!line.text.includes("[^")) continue;
    if (insideCode(state, line.from)) continue;
    const defMatch = DEF_LINE_RE.exec(line.text);
    if (defMatch) {
      const id = defMatch[1]!;
      if (!definitions.has(id)) {
        definitions.set(id, {
          from: line.from,
          to: line.from + id.length + 4,
          text: defMatch[2]!.trim(),
        });
      }
      continue;
    }
    REF_RE.lastIndex = 0;
    let refMatch: RegExpExecArray | null;
    while ((refMatch = REF_RE.exec(line.text)) !== null) {
      const from = line.from + refMatch.index;
      if (insideCode(state, from)) continue;
      references.push({ id: refMatch[1]!, from, to: from + refMatch[0].length });
    }
  }
  return { definitions, references };
}

/** 正文脚注上标 Widget：悬停展示脚注释义，点击跳到对应定义行。 */
class FootnoteRefWidget extends WidgetType {
  constructor(
    private readonly id: string,
    private readonly targetFrom: number | null,
    private readonly preview: string,
  ) {
    super();
  }

  eq(other: FootnoteRefWidget): boolean {
    return other.id === this.id && other.targetFrom === this.targetFrom && other.preview === this.preview;
  }

  toDOM(view: EditorView): HTMLElement {
    const sup = document.createElement("sup");
    sup.className = this.targetFrom !== null ? "qc-footnote-ref is-resolved" : "qc-footnote-ref";
    sup.textContent = `[${this.id}]`;
    sup.title = this.preview ? `${this.id}：${this.preview}` : `脚注 ${this.id}（未找到定义）`;
    if (this.targetFrom !== null) {
      sup.addEventListener("mousedown", (event) => {
        event.preventDefault();
        event.stopPropagation();
        view.dispatch({
          selection: { anchor: this.targetFrom! },
          effects: EditorView.scrollIntoView(this.targetFrom!, { y: "center" }),
        });
        view.focus();
      });
    }
    return sup;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

/** 构造脚注上标与定义标记装饰。 */
function buildFootnoteDecorations(state: EditorState): DecorationSet {
  const index = collectFootnotes(state);
  const ranges: Range<Decoration>[] = [];
  for (const ref of index.references) {
    if (sourceSelectionTouches(state, ref.from, ref.to)) continue;
    const def = index.definitions.get(ref.id);
    ranges.push(
      Decoration.replace({
        widget: new FootnoteRefWidget(ref.id, def ? def.from : null, def?.text ?? ""),
      }).range(ref.from, ref.to),
    );
  }
  for (const [, def] of index.definitions) {
    const line = state.doc.lineAt(def.from);
    ranges.push(Decoration.line({ class: "qc-footnote-def-line" }).range(line.from));
  }
  return Decoration.set(ranges, true);
}

/** 脚注扩展：将 `[^1]` 渲染为可悬停预览、点击跳转的上标徽章，并弱化文末定义行排版。 */
export function markdownFootnotesExtension(): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildFootnoteDecorations(view.state);
      }

      update(update: ViewUpdate): void {
        if (
          update.docChanged
          || update.selectionSet
          || update.viewportChanged
          || readingModeChanged(update.startState, update.state)
          || syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildFootnoteDecorations(update.state);
        }
      }
    },
    { decorations: (instance) => instance.decorations },
  );

  const theme = EditorView.theme({
    ".qc-footnote-ref": {
      marginLeft: "1px",
      padding: "0 2px",
      fontFamily: "var(--font-ui)",
      fontSize: "0.75em",
      color: "var(--qc-ink-3)",
    },
    ".qc-footnote-ref.is-resolved": {
      color: "var(--qc-accent)",
      cursor: "pointer",
    },
    ".qc-footnote-def-line": {
      fontSize: "0.9em",
      color: "var(--qc-ink-2)",
    },
  });

  return [plugin, theme];
}
