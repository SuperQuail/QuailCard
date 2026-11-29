import type { CompletionContext, CompletionResult, CompletionSource } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import { readingMode, readingModeChanged } from "./readingMode";

/** 不应识别行内标签的语法节点：代码块、行内代码、链接、公式与 frontmatter。 */
const SKIPPED_TAG_NODES = new Set([
  "InlineCode",
  "FencedCode",
  "CodeBlock",
  "Frontmatter",
  "Link",
  "Autolink",
  "URL",
  "WikiLink",
  "InlineMath",
  "DisplayMath",
  "HeaderMark",
]);

/** 匹配正文中的 #标签（支持中英文、数字、下划线、连字符与层级斜杠），排除纯数字与十六进制色值。 */
const INLINE_TAG_RE = /(^|[\s(（【\[])#([\p{L}\p{N}_\-/]+)/gu;
const PURE_NUMBER_OR_HEX = /^(?:\d+|[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/;

/** 判断位置是否处于代码、链接或 frontmatter 内部。 */
function insideSkippedTagNode(state: EditorState, pos: number): boolean {
  let node: ReturnType<typeof syntaxTree>["topNode"] | null = syntaxTree(state).resolveInner(pos, 1);
  while (node) {
    if (SKIPPED_TAG_NODES.has(node.name)) return true;
    node = node.parent;
  }
  return false;
}

/** 扫描文档中所有合法行内 #标签 位置，供装饰与点击定位共用。 */
export function collectInlineTags(state: EditorState): Array<{ from: number; to: number; tag: string }> {
  const result: Array<{ from: number; to: number; tag: string }> = [];
  const doc = state.doc;
  for (let lineNum = 1; lineNum <= doc.lines; lineNum++) {
    const line = doc.line(lineNum);
    if (!line.text.includes("#")) continue;
    INLINE_TAG_RE.lastIndex = 0;
    let match: RegExpExecArray | null;
    while ((match = INLINE_TAG_RE.exec(line.text)) !== null) {
      const prefixLen = match[1]!.length;
      const tag = match[2]!.replace(/^\/+|\/+$/g, "");
      if (!tag || PURE_NUMBER_OR_HEX.test(tag)) continue;
      const from = line.from + match.index + prefixLen;
      const to = from + 1 + match[2]!.length;
      if (insideSkippedTagNode(state, from)) continue;
      result.push({ from, to, tag });
    }
  }
  return result;
}

/** 构造行内 #标签 的药丸高亮装饰。 */
function buildTagDecorations(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const reading = state.facet(readingMode);
  for (const item of collectInlineTags(state)) {
    ranges.push(
      Decoration.mark({
        class: reading ? "qc-inline-tag is-reading" : "qc-inline-tag",
        attributes: {
          "data-inline-tag": item.tag,
          title: reading ? `点击筛选标签 #${item.tag}` : `Ctrl/Cmd+点击筛选标签 #${item.tag}`,
        },
      }).range(item.from, item.to),
    );
  }
  return Decoration.set(ranges, true);
}

/** 行内 #标签 装饰与点击筛选扩展。 */
export function inlineTagsExtension(onTagClick?: (tag: string) => void): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildTagDecorations(view.state);
      }

      update(update: ViewUpdate): void {
        if (
          update.docChanged
          || update.viewportChanged
          || readingModeChanged(update.startState, update.state)
          || syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildTagDecorations(update.state);
        }
      }
    },
    {
      decorations: (instance) => instance.decorations,
      eventHandlers: {
        mousedown(event, view) {
          if (!onTagClick || event.button !== 0) return false;
          const reading = view.state.facet(readingMode);
          if (!reading && !event.ctrlKey && !event.metaKey) return false;
          const target = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-inline-tag]");
          const tag = target?.dataset.inlineTag;
          if (!tag) return false;
          event.preventDefault();
          onTagClick(tag);
          return true;
        },
      },
    },
  );

  const theme = EditorView.theme({
    ".qc-inline-tag": {
      padding: "0 5px",
      borderRadius: "999px",
      backgroundColor: "var(--qc-accent-soft)",
      color: "var(--qc-accent-strong)",
      fontFamily: "var(--font-ui)",
      fontSize: "0.86em",
    },
    ".qc-inline-tag.is-reading": {
      cursor: "pointer",
    },
  });

  return [plugin, theme];
}

/** `#` 触发的 Vault 已有标签补全源，由主编辑器统一合并进 autocompletion。 */
export function tagCompletionSource(getTags: () => string[]): CompletionSource {
  return (context: CompletionContext): CompletionResult | null => {
    const match = context.matchBefore(/(?:^|[\s(（【\[])#[\p{L}\p{N}_\-/]*$/u);
    if (!match) return null;
    const hashPos = match.from + match.text.indexOf("#");
    if (insideSkippedTagNode(context.state, hashPos)) return null;
    const typed = match.text.slice(match.text.indexOf("#") + 1).toLowerCase();
    const tags = getTags()
      .filter((tag) => !typed || tag.toLowerCase().includes(typed))
      .slice(0, 30);
    if (tags.length === 0) return null;
    return {
      from: hashPos + 1,
      to: context.pos,
      options: tags.map((tag) => ({ label: tag, type: "keyword", detail: "标签" })),
      filter: false,
    };
  };
}
