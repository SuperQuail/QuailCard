import type { Completion, CompletionContext, CompletionResult, CompletionSource } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";
import { EditorSelection, type EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

/** 不应弹出斜杠插入菜单的语法上下文。 */
const SKIPPED_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "Frontmatter", "Link", "URL", "WikiLink"]);

/** 斜杠菜单动作定义。 */
interface SlashItem {
  label: string;
  keywords: string;
  detail: string;
  insert?: string;
  cursorOffset?: number;
  action?: "image";
}

/** 内置块级斜杠插入项：覆盖高频笔记排版与学习自测场景。 */
const SLASH_ITEMS: readonly SlashItem[] = [
  { label: "h1", keywords: "h1 一级标题 标题 heading", detail: "一级标题", insert: "# ", cursorOffset: 2 },
  { label: "h2", keywords: "h2 二级标题 标题 heading", detail: "二级标题", insert: "## ", cursorOffset: 3 },
  { label: "h3", keywords: "h3 三级标题 标题 heading", detail: "三级标题", insert: "### ", cursorOffset: 4 },
  { label: "todo", keywords: "todo task 待办 复选框 任务", detail: "待办列表", insert: "- [ ] ", cursorOffset: 6 },
  {
    label: "table",
    keywords: "table 表格",
    detail: "Markdown 表格",
    insert: "| 列 1 | 列 2 |\n| --- | --- |\n| 内容 | 内容 |",
    cursorOffset: 2,
  },
  { label: "code", keywords: "code 代码 代码块", detail: "围栏代码块", insert: "```\n\n```", cursorOffset: 3 },
  { label: "math", keywords: "math latex 公式 数学", detail: "块级数学公式", insert: "$$\n\n$$", cursorOffset: 3 },
  { label: "tip", keywords: "tip callout 提示 提示块", detail: "提示块（Tip）", insert: "> [!tip] 提示\n> ", cursorOffset: 14 },
  { label: "warning", keywords: "warning warn 注意 警告 提示块", detail: "注意块（Warning）", insert: "> [!warning] 注意\n> ", cursorOffset: 18 },
  { label: "answer", keywords: "answer fold 解析 折叠 自测", detail: "可折叠解析块", insert: "> [!answer]- 点击查看解析\n> ", cursorOffset: 22 },
  { label: "hr", keywords: "hr divider 分割线 横线", detail: "水平分割线", insert: "---\n", cursorOffset: 4 },
  { label: "image", keywords: "image img 图片 插入图片", detail: "从文件选择插入图片…", action: "image" },
];

/** 判断光标是否位于代码、链接或 frontmatter 内部。 */
function insideSkipped(state: EditorState, pos: number): boolean {
  let node: ReturnType<typeof syntaxTree>["topNode"] | null = syntaxTree(state).resolveInner(pos, -1);
  while (node) {
    if (SKIPPED_NODES.has(node.name)) return true;
    node = node.parent;
  }
  return false;
}

/** 斜杠菜单可注入动作：插入本地图片需由宿主触发系统文件框。 */
export interface SlashMenuOptions {
  onPickImage?: () => void;
}

/**
 * 行首 `/` 触发的轻量块插入补全源。
 *
 * 契约：仅在空行或行首空白后输入 `/` 时触发，避免正文中的路径或 URL（如 `a/b`、`https://`）误弹菜单。
 */
export function slashCompletionSource(options: SlashMenuOptions = {}): CompletionSource {
  return (context: CompletionContext): CompletionResult | null => {
    const line = context.state.doc.lineAt(context.pos);
    const before = line.text.slice(0, context.pos - line.from);
    const match = /^(\s*)\/([\p{L}\p{N}_-]*)$/u.exec(before);
    if (!match) return null;
    const slashFrom = line.from + match[1]!.length;
    if (insideSkipped(context.state, slashFrom)) return null;
    const query = match[2]!.trim().toLowerCase();

    const matched = SLASH_ITEMS.filter(
      (item) => !query || item.label.includes(query) || item.keywords.toLowerCase().includes(query),
    );
    if (matched.length === 0) return null;

    const completionOptions: Completion[] = matched.map((item) => ({
      label: `/${item.label}`,
      detail: item.detail,
      type: "keyword",
      apply: (view: EditorView, _completion: Completion, from: number, to: number) => {
        if (item.action === "image") {
          view.dispatch({ changes: { from, to, insert: "" } });
          options.onPickImage?.();
          return;
        }
        const text = item.insert ?? "";
        const anchor = from + Math.min(item.cursorOffset ?? text.length, text.length);
        view.dispatch({
          changes: { from, to, insert: text },
          selection: EditorSelection.cursor(anchor),
          scrollIntoView: true,
        });
      },
    }));

    return {
      from: slashFrom,
      to: context.pos,
      options: completionOptions,
      filter: false,
    };
  };
}
