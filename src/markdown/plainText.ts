import { listMarker, parseNoteBlocks, splitInline } from "./model";
import type { NoteBlock } from "./types";

/** 展开正文中残留的 Obsidian 风格双链，保留可读别名或目标文字。 */
function unwrapWikilinks(text: string): string {
  return text
    .replace(/!\[\[([^\]]+)\]\]/g, (_match, inner: string) => inner.trim())
    .replace(/\[\[([^\]]+)\]\]/g, (_match, inner: string) => {
      const pipe = inner.indexOf("|");
      if (pipe >= 0) return inner.slice(pipe + 1).trim();
      return inner.replace(/#/g, " ").trim();
    });
}

/** 把一行 Markdown 行内语法转为干净纯文本，复用与正文渲染一致的语法树拆分。 */
function inlinePlainText(text: string): string {
  const joined = splitInline(text).map((span) => span.text).join("");
  return unwrapWikilinks(joined);
}

/** 将单个结构化 Markdown 块转为可读纯文本，保留列表层级、代码正文与制表符表格。 */
function blockPlainText(block: NoteBlock): string {
  switch (block.type) {
    case "hr":
      return "";
    case "code":
      return block.text.replace(/\n+$/, "");
    case "list":
      return block.items
        .map((item) => `${"  ".repeat(item.depth)}${listMarker(item)} ${inlinePlainText(item.text)}`)
        .join("\n");
    case "table":
      return [block.header, ...block.rows]
        .map((row) => row.map((cell) => inlinePlainText(cell)).join("\t"))
        .join("\n");
    case "heading":
    case "p":
    case "card":
    case "quote":
      return inlinePlainText(block.text);
  }
}

/**
 * 将 Markdown 消息正文转换为适合粘贴到外部文档的纯文本。
 *
 * 契约：纯函数、不抛错；去除标题/强调/链接/围栏/公式定界符等语法标记，保留正文内容与段落换行。
 */
export function markdownToPlainText(markdown: string): string {
  const normalized = markdown.replace(/\r\n?/g, "\n").trim();
  if (!normalized) return "";
  return parseNoteBlocks(normalized)
    .map(blockPlainText)
    .filter((segment) => segment.trim().length > 0)
    .join("\n\n")
    .trim();
}

/** 提取单行有界引用摘要，按 Unicode 码点截断，用于发送框和气泡引用预览。 */
export function messageQuoteExcerpt(markdown: string, maxLength = 200): string {
  const plain = markdownToPlainText(markdown) || markdown;
  const compact = plain.replace(/\s+/g, " ").trim();
  if (!compact) return "";
  const chars = Array.from(compact);
  return chars.length > maxLength ? `${chars.slice(0, maxLength).join("")}…` : compact;
}
