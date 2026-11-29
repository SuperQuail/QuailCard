import { tags as t } from "@lezer/highlight";
import type { Element, InlineContext, MarkdownConfig } from "@lezer/markdown";

/** 荧光高亮 `==重点==` 节点名。 */
export const HIGHLIGHT = "Highlight";
/** 荧光高亮定界符 `==` 节点名。 */
export const HIGHLIGHT_MARK = "HighlightMark";

const EQUALS = 61;
const NEWLINE = 10;
const CARRIAGE = 13;

/** 空白判定：高亮内容首尾不允许为空白，避免普通等号公式 `a == b` 被误识别。 */
function isSpace(code: number): boolean {
  return code === 32 || code === 9 || code === NEWLINE || code === CARRIAGE;
}

/**
 * 解析 `==高亮内容==` 行内语法。
 *
 * 契约：必须单行闭合，开定界符后与闭定界符前不能是空白，且不能是 `===` 连续三个等号；
 * 不满足条件时返回 -1 原样保留，防止破坏代码或数学比较式。
 */
function parseHighlight(cx: InlineContext, next: number, pos: number): number {
  if (next !== EQUALS || cx.char(pos + 1) !== EQUALS || cx.char(pos + 2) === EQUALS) {
    return -1;
  }
  const contentFrom = pos + 2;
  if (contentFrom >= cx.end || isSpace(cx.char(contentFrom))) {
    return -1;
  }
  for (let i = contentFrom; i < cx.end - 1; i++) {
    const code = cx.char(i);
    if (code === NEWLINE || code === CARRIAGE) return -1;
    if (code === 92 /* \ */ && i + 1 < cx.end) {
      i++;
      continue;
    }
    if (code === EQUALS && cx.char(i + 1) === EQUALS) {
      if (i === contentFrom || isSpace(cx.char(i - 1))) continue;
      if (cx.char(i + 2) === EQUALS) continue;
      const children: Element[] = [
        cx.elt(HIGHLIGHT_MARK, pos, contentFrom),
        cx.elt(HIGHLIGHT_MARK, i, i + 2),
      ];
      return cx.addElement(cx.elt(HIGHLIGHT, pos, i + 2, children));
    }
  }
  return -1;
}

/** 荧光高亮语法扩展：编辑器与显示侧共用，确保高亮语义一致。 */
export const highlightExtension: MarkdownConfig = {
  defineNodes: [
    { name: HIGHLIGHT_MARK, style: t.processingInstruction },
    { name: HIGHLIGHT, style: t.inserted },
  ],
  parseInline: [{ name: "Highlight", parse: parseHighlight }],
};
