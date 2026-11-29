import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import { readingMode, readingModeChanged, sourceSelectionTouches } from "./readingMode";

/**
 * 块级行样式与注释隐藏装饰：
 * - 引用块（Blockquote）：为每行挂左竖线与嵌套缩进类，解决 `>` 隐藏后视觉边界消失的问题；
 * - 标题行（H1-H6）：为 `.cm-line` 挂真实上下留白（inline span 的 margin 在 CSS 中无效）；
 * - 缩进代码块（CodeBlock）：复用代码行底色与等宽字体；
 * - 列表项（ListItem）：计算悬挂缩进量，长列表换行对齐正文起点而非退回第 0 列；
 * - 注释（<!-- ... --> / %% ... %%）：失焦或阅读态自动隐藏，不干扰正文字流。
 */
function buildBlockDecorations(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const doc = state.doc;
  const reading = state.facet(readingMode);
  const quoteLines = new Map<number, number>();
  const headingLines = new Map<number, number>();
  const codeLines = new Set<number>();
  const listIndentLines = new Map<number, number>();

  syntaxTree(state).iterate({
    enter(node) {
      const heading = /^(?:ATX|Setext)Heading([1-6])$/.exec(node.name);
      if (heading) {
        const level = Number(heading[1]);
        const lineNum = doc.lineAt(node.from).number;
        headingLines.set(lineNum, level);
        return;
      }
      if (node.name === "Blockquote") {
        // 计算当前引用块嵌套深度（1~3），便于多层引用叠加左竖线缩进。
        let depth = 1;
        for (let parent = node.node.parent; parent; parent = parent.parent) {
          if (parent.name === "Blockquote") depth++;
        }
        const first = doc.lineAt(node.from).number;
        const last = doc.lineAt(node.to).number;
        for (let lineNum = first; lineNum <= last; lineNum++) {
          const prev = quoteLines.get(lineNum) ?? 0;
          if (depth > prev) quoteLines.set(lineNum, Math.min(depth, 3));
        }
        return;
      }
      if (node.name === "CodeBlock") {
        const first = doc.lineAt(node.from).number;
        const last = doc.lineAt(node.to).number;
        for (let lineNum = first; lineNum <= last; lineNum++) {
          codeLines.add(lineNum);
        }
        return false;
      }
      if (node.name === "ListItem") {
        const line = doc.lineAt(node.from);
        const match = /^(\s*)(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/.exec(line.text);
        if (match) {
          // 依据缩进与列表标记长度估算悬挂缩进（ch），保持多行列表正文对齐。
          const leadingSpaces = match[1]!.replace(/\t/g, "  ").length;
          const markerCols = Math.min(6, match[0].length - match[1]!.length);
          const indentCh = Math.min(20, leadingSpaces + Math.max(2, markerCols));
          listIndentLines.set(line.number, indentCh);
        }
        return;
      }
      if (node.name === "Comment" || node.name === "CommentBlock") {
        if (!sourceSelectionTouches(state, node.from, node.to)) {
          const singleLine = doc.lineAt(node.from).number === doc.lineAt(node.to).number;
          if (singleLine) {
            ranges.push(Decoration.replace({}).range(node.from, node.to));
          } else if (reading) {
            // 多行注释在阅读态按行隐藏文本，避免 ViewPlugin 跨行 replace 报错。
            const first = doc.lineAt(node.from).number;
            const last = doc.lineAt(node.to).number;
            for (let lineNum = first; lineNum <= last; lineNum++) {
              ranges.push(Decoration.line({ class: "qc-hidden-comment-line" }).range(doc.line(lineNum).from));
            }
          }
        }
        return false;
      }
    },
  });

  // Obsidian 风格单行 %% 注释 %% 在失焦/阅读态同样隐藏。
  for (let lineNum = 1; lineNum <= doc.lines; lineNum++) {
    const line = doc.line(lineNum);
    if (!line.text.includes("%%")) continue;
    const regex = /%%[^%\n]+%%/g;
    let match: RegExpExecArray | null;
    while ((match = regex.exec(line.text)) !== null) {
      const from = line.from + match.index;
      const to = from + match[0].length;
      if (!sourceSelectionTouches(state, from, to)) {
        ranges.push(Decoration.replace({}).range(from, to));
      }
    }
  }

  for (const [lineNum, level] of headingLines) {
    ranges.push(
      Decoration.line({ class: `qc-md-heading-line qc-md-heading-line-${level}` }).range(doc.line(lineNum).from),
    );
  }
  for (const [lineNum, depth] of quoteLines) {
    ranges.push(
      Decoration.line({ class: `qc-md-quote-line qc-md-quote-depth-${depth}` }).range(doc.line(lineNum).from),
    );
  }
  for (const lineNum of codeLines) {
    ranges.push(Decoration.line({ class: "qc-code-line" }).range(doc.line(lineNum).from));
  }
  for (const [lineNum, indentCh] of listIndentLines) {
    ranges.push(
      Decoration.line({
        class: "qc-list-hang-line",
        attributes: { style: `--qc-list-indent: ${indentCh}ch` },
      }).range(doc.line(lineNum).from),
    );
  }

  return Decoration.set(ranges, true);
}

/** 块级排版装饰扩展：提供引用左竖线、标题真实留白、缩进代码块样式、悬挂缩进与注释隐藏。 */
export function markdownBlocksExtension(): Extension {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildBlockDecorations(view.state);
      }

      update(update: ViewUpdate): void {
        if (
          update.docChanged
          || update.selectionSet
          || update.viewportChanged
          || readingModeChanged(update.startState, update.state)
          || syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildBlockDecorations(update.state);
        }
      }
    },
    { decorations: (plugin) => plugin.decorations },
  );
}
