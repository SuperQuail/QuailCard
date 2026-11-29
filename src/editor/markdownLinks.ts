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

/** 标准外链打开回调：由宿主委托后端协议白名单打开系统浏览器。 */
export type ExternalLinkOpenHandler = (url: string) => void;

/** 判断链接是否为可打开的标准外部地址，避免对纯锚点或非法协议挂点击提示。 */
export function isExternalHref(href: string): boolean {
  return /^(?:https?:\/\/|mailto:)/i.test(href.trim());
}

/** 从 Link 或 Autolink 节点中安全提取目标 URL。 */
function extractLinkUrl(node: ReturnType<typeof syntaxTree>["topNode"], state: EditorState): string | null {
  const urlNode = node.getChild("URL");
  if (urlNode) {
    return state.doc.sliceString(urlNode.from, urlNode.to).trim();
  }
  if (node.name === "Autolink") {
    return state.doc.sliceString(node.from, node.to).replace(/^<|>$/g, "").trim();
  }
  return null;
}

/** 为可见标准外链挂上悬停 URL 提示与可点击样式。 */
function buildLinkDecorations(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const reading = state.facet(readingMode);
  syntaxTree(state).iterate({
    enter(node) {
      if (node.name !== "Link" && node.name !== "Autolink") return;
      const url = extractLinkUrl(node.node, state);
      if (!url || !isExternalHref(url)) return;
      ranges.push(
        Decoration.mark({
          class: reading ? "qc-ext-link is-reading" : "qc-ext-link",
          attributes: {
            title: reading ? `点击打开：${url}` : `Ctrl/Cmd+点击打开：${url}`,
          },
        }).range(node.from, node.to),
      );
      return false;
    },
  });
  return Decoration.set(ranges, true);
}

/** 在点击坐标处向上查找标准 Link / Autolink 节点并返回外部 URL。 */
function linkUrlAt(event: MouseEvent, view: EditorView): string | null {
  let position: number;
  try {
    position = view.posAtCoords({ x: event.clientX, y: event.clientY })
      ?? view.posAtDOM(event.target as Node, 0);
  } catch {
    return null;
  }
  let node: ReturnType<typeof syntaxTree>["topNode"] | null = syntaxTree(view.state).resolveInner(position, 1);
  while (node && node.name !== "Link" && node.name !== "Autolink") {
    node = node.parent;
  }
  if (!node) return null;
  const url = extractLinkUrl(node, view.state);
  return url && isExternalHref(url) ? url : null;
}

/**
 * 标准 Markdown 链接点击扩展：
 * - 阅读态单击直接打开；
 * - 编辑态按住 Ctrl/Cmd 点击打开，普通点击保持进入编辑；
 * - 打开动作完全交给宿主（最终由 Rust 白名单校验协议）。
 */
export function markdownExternalLinks(onOpen: ExternalLinkOpenHandler): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildLinkDecorations(view.state);
      }

      update(update: ViewUpdate): void {
        if (
          update.docChanged
          || update.viewportChanged
          || readingModeChanged(update.startState, update.state)
          || syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildLinkDecorations(update.state);
        }
      }
    },
    {
      decorations: (instance) => instance.decorations,
      eventHandlers: {
        mousedown(event, view) {
          if (event.button !== 0) return false;
          const reading = view.state.facet(readingMode);
          if (!reading && !event.ctrlKey && !event.metaKey) return false;
          const url = linkUrlAt(event as MouseEvent, view);
          if (!url) return false;
          event.preventDefault();
          onOpen(url);
          return true;
        },
      },
    },
  );

  const theme = EditorView.theme({
    ".qc-ext-link.is-reading": {
      cursor: "pointer",
    },
  });

  return [plugin, theme];
}
