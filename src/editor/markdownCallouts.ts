import { syntaxTree } from "@codemirror/language";
import { StateField, type EditorState, type Extension, type Range } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import katex from "katex";
import { splitInline } from "../markdown/model";
import { focusSourceOnClick } from "./sourceOnClick";
import { readingMode, readingModeChanged, sourceSelectionTouches } from "./readingMode";

/** 提示块元数据：含类型、语义色调、可折叠标记与正文行。 */
export interface CalloutBlock {
  from: number;
  to: number;
  kind: string;
  tone: "info" | "tip" | "warning" | "danger" | "quote";
  title: string;
  fold: "+" | "-" | null;
  body: string;
}

/** Callout 头部正则：`> [!tip]- 可选标题`。 */
const CALLOUT_HEADER = /^\s*>\s*\[!([a-zA-Z]+)\]([+-])?(?:\s+(.*))?$/;

/** 不同类型映射的默认中文标题与语义色。 */
const CALLOUT_PRESETS: Record<string, { label: string; tone: CalloutBlock["tone"] }> = {
  note: { label: "笔记", tone: "info" },
  info: { label: "信息", tone: "info" },
  abstract: { label: "摘要", tone: "info" },
  summary: { label: "总结", tone: "info" },
  tip: { label: "提示", tone: "tip" },
  hint: { label: "提示", tone: "tip" },
  success: { label: "正确", tone: "tip" },
  answer: { label: "解析", tone: "tip" },
  warning: { label: "注意", tone: "warning" },
  caution: { label: "注意", tone: "warning" },
  question: { label: "思考", tone: "warning" },
  important: { label: "重点", tone: "warning" },
  danger: { label: "警告", tone: "danger" },
  error: { label: "易错", tone: "danger" },
  bug: { label: "问题", tone: "danger" },
  quote: { label: "引用", tone: "quote" },
  example: { label: "示例", tone: "info" },
};

/** 收集文档中的标准 Callout 引用块。 */
export function collectCallouts(state: EditorState): CalloutBlock[] {
  const blocks: CalloutBlock[] = [];
  syntaxTree(state).iterate({
    enter(node) {
      if (node.name !== "Blockquote") return;
      // 跳过嵌套引用块内部，只按顶层引用块解析 Callout。
      if (node.node.parent?.name === "Blockquote") return false;
      const raw = state.doc.sliceString(node.from, node.to);
      const lines = raw.split("\n");
      const match = CALLOUT_HEADER.exec(lines[0] ?? "");
      if (!match) return;
      const kind = match[1]!.toLowerCase();
      const preset = CALLOUT_PRESETS[kind] ?? { label: match[1]!, tone: "info" as const };
      const fold = (match[2] === "+" || match[2] === "-") ? match[2] : null;
      const title = match[3]?.trim() || preset.label;
      const body = lines
        .slice(1)
        .map((line) => line.replace(/^\s*>\s?/, ""))
        .join("\n")
        .trim();
      blocks.push({
        from: node.from,
        to: node.to,
        kind,
        tone: preset.tone,
        title,
        fold,
        body,
      });
      return false;
    },
  });
  return blocks;
}

/** 将行内片段安全渲染到目标元素中，不解析任意 HTML。 */
function renderInlineTo(target: HTMLElement, text: string): void {
  for (const span of splitInline(text)) {
    if (span.kind === "math") {
      const mathEl = target.appendChild(document.createElement("span"));
      mathEl.className = `qc-math${span.display ? " is-display" : ""}`;
      try {
        katex.render(span.text, mathEl, { displayMode: Boolean(span.display), throwOnError: false });
      } catch {
        mathEl.textContent = span.text;
      }
      continue;
    }
    if (span.kind === "code") {
      const code = target.appendChild(document.createElement("code"));
      code.className = "qc-md-code";
      code.textContent = span.text;
      continue;
    }
    if (span.kind === "highlight") {
      const mark = target.appendChild(document.createElement("mark"));
      mark.className = "qc-md-highlight";
      mark.textContent = span.text;
      continue;
    }
    if (span.kind === "bold") {
      const strong = target.appendChild(document.createElement("strong"));
      strong.textContent = span.text;
      continue;
    }
    if (span.kind === "italic") {
      const em = target.appendChild(document.createElement("em"));
      em.textContent = span.text;
      continue;
    }
    if (span.kind === "strike") {
      const strike = target.appendChild(document.createElement("s"));
      strike.textContent = span.text;
      continue;
    }
    if (span.kind === "link") {
      const link = target.appendChild(document.createElement("span"));
      link.className = "qc-md-link";
      link.textContent = span.text;
      continue;
    }
    target.append(document.createTextNode(span.text));
  }
}

/** 记住当前会话内每个折叠 Callout 的展开态，重绘不闪回默认折叠状态。 */
const calloutFoldStates = new Map<string, boolean>();

/** 可折叠 Callout 预览 Widget：支持语义配色、点击标题展开收起与点击正文回源码编辑。 */
class CalloutWidget extends WidgetType {
  constructor(private readonly block: CalloutBlock, private readonly reading: boolean) {
    super();
  }

  eq(other: CalloutWidget): boolean {
    return other.block.from === this.block.from
      && other.block.to === this.block.to
      && other.block.kind === this.block.kind
      && other.block.title === this.block.title
      && other.block.fold === this.block.fold
      && other.block.body === this.block.body
      && other.reading === this.reading;
  }

  toDOM(view: EditorView): HTMLElement {
    const card = document.createElement("aside");
    card.className = `qc-callout is-${this.block.tone}`;

    const key = `${this.block.from}:${this.block.kind}:${this.block.title}`;
    let collapsed = this.block.fold === null
      ? false
      : (calloutFoldStates.get(key) ?? this.block.fold === "-");

    const header = card.appendChild(document.createElement("div"));
    header.className = "qc-callout-header";

    if (this.block.fold !== null) {
      const toggle = header.appendChild(document.createElement("button"));
      toggle.type = "button";
      toggle.className = "qc-callout-toggle";
      toggle.setAttribute("aria-expanded", String(!collapsed));
      toggle.textContent = collapsed ? "▸" : "▾";
      const title = header.appendChild(document.createElement("span"));
      title.className = "qc-callout-title";
      title.textContent = this.block.title;
      const flip = (event: Event): void => {
        event.preventDefault();
        event.stopPropagation();
        collapsed = !collapsed;
        calloutFoldStates.set(key, collapsed);
        toggle.textContent = collapsed ? "▸" : "▾";
        toggle.setAttribute("aria-expanded", String(!collapsed));
        bodyEl.hidden = collapsed;
        view.requestMeasure();
      };
      toggle.addEventListener("click", flip);
      title.style.cursor = "pointer";
      title.addEventListener("click", flip);
    } else {
      const title = header.appendChild(document.createElement("span"));
      title.className = "qc-callout-title";
      title.textContent = this.block.title;
    }

    if (!this.reading) {
      const editBtn = header.appendChild(document.createElement("button"));
      editBtn.type = "button";
      editBtn.className = "qc-callout-edit";
      editBtn.textContent = "编辑";
      editBtn.addEventListener("click", (event) => {
        event.preventDefault();
        event.stopPropagation();
        if (view.state.facet(readingMode)) return;
        view.dispatch({ selection: { anchor: this.block.from }, scrollIntoView: true });
        view.focus();
      });
    }

    const bodyEl = card.appendChild(document.createElement("div"));
    bodyEl.className = "qc-callout-body";
    bodyEl.hidden = collapsed;
    if (this.block.body) {
      for (const line of this.block.body.split("\n")) {
        const p = bodyEl.appendChild(document.createElement("p"));
        renderInlineTo(p, line);
      }
    }

    focusSourceOnClick(card, view, () => this.block.from, (target) => (
      Boolean(target.closest(".qc-callout-toggle, .qc-callout-edit"))
      || (this.block.fold !== null && Boolean(target.closest(".qc-callout-title")))
    ));
    return card;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

/** 选区未接触的 Callout 整块替换为语义卡片，光标进入即切回源码编辑。 */
function buildCalloutDecorations(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const reading = state.facet(readingMode);
  for (const block of collectCallouts(state)) {
    if (sourceSelectionTouches(state, block.from, block.to)) continue;
    ranges.push(
      Decoration.replace({ widget: new CalloutWidget(block, reading), block: true }).range(block.from, block.to),
    );
  }
  return Decoration.set(ranges, true);
}

/** 块级 Callout 提示卡片状态字段。 */
const calloutField = StateField.define<DecorationSet>({
  create: buildCalloutDecorations,
  update(value, transaction) {
    return transaction.docChanged
      || transaction.selection
      || readingModeChanged(transaction.startState, transaction.state)
      || syntaxTree(transaction.startState) !== syntaxTree(transaction.state)
      ? buildCalloutDecorations(transaction.state)
      : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Callout 主题样式：浅柔和底色 + 左侧语义色条，深浅色主题自动跟随全局 token。 */
const calloutTheme = EditorView.theme({
  ".qc-callout": {
    margin: "12px 0",
    padding: "10px 14px",
    borderRadius: "8px",
    border: "1px solid var(--qc-hairline)",
    borderLeftWidth: "3px",
    borderLeftColor: "var(--qc-accent)",
    backgroundColor: "color-mix(in srgb, var(--qc-accent) 7%, var(--qc-bg-paper))",
  },
  ".qc-callout.is-tip": {
    borderLeftColor: "var(--qc-success)",
    backgroundColor: "color-mix(in srgb, var(--qc-success) 8%, var(--qc-bg-paper))",
  },
  ".qc-callout.is-warning": {
    borderLeftColor: "var(--qc-warning)",
    backgroundColor: "color-mix(in srgb, var(--qc-warning) 9%, var(--qc-bg-paper))",
  },
  ".qc-callout.is-danger": {
    borderLeftColor: "var(--qc-danger)",
    backgroundColor: "color-mix(in srgb, var(--qc-danger) 8%, var(--qc-bg-paper))",
  },
  ".qc-callout.is-quote": {
    borderLeftColor: "var(--qc-ink-3)",
    backgroundColor: "var(--qc-bg-side)",
  },
  ".qc-callout-header": {
    display: "flex",
    alignItems: "center",
    gap: "6px",
    fontFamily: "var(--font-ui)",
    fontSize: "13px",
    fontWeight: "600",
    color: "var(--qc-ink)",
  },
  ".qc-callout-toggle": {
    width: "18px",
    height: "18px",
    padding: "0",
    border: "none",
    background: "transparent",
    color: "var(--qc-ink-3)",
    cursor: "pointer",
  },
  ".qc-callout-title": {
    flex: "1",
  },
  ".qc-callout-edit": {
    padding: "1px 6px",
    borderRadius: "4px",
    fontSize: "11px",
    fontWeight: "400",
    color: "var(--qc-ink-3)",
    cursor: "pointer",
  },
  ".qc-callout-body": {
    marginTop: "6px",
    color: "var(--qc-ink-2)",
  },
  ".qc-callout-body p": {
    margin: "0 0 4px",
  },
  ".qc-callout-body p:last-child": {
    marginBottom: "0",
  },
});

/** 提示块（Callout）扩展：支持 `> [!tip]`、`> [!warning]` 与 `> [!answer]-` 可折叠自测解析块。 */
export function markdownCalloutExtension(): Extension {
  return [calloutField, calloutTheme];
}
