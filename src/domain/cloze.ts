/**
 * 挖空填空卡（Cloze）纯领域解析与快捷包裹工具。
 *
 * 支持三种自然写法：
 * - `{{c1::关键词::可选提示}}`（带组号与提示）
 * - `{{c1::关键词}}`（带组号）
 * - `{{关键词}}`（极简写法，自动视为 c1）
 */

export type ClozeSegment =
  | { kind: "text"; text: string }
  | { kind: "blank"; id: string; group: number; answer: string; hint: string };

const CLOZE_PATTERN = /\{\{([\s\S]+?)\}\}/g;

/** 将含挖空标记的题干拆分为普通文本片段与可交互挖空片段。 */
export function parseClozeSegments(text: string): ClozeSegment[] {
  if (!text) return [];
  const segments: ClozeSegment[] = [];
  let cursor = 0;
  let blankIndex = 0;
  for (const match of text.matchAll(CLOZE_PATTERN)) {
    const start = match.index ?? 0;
    const raw = match[0];
    const inner = (match[1] ?? "").trim();
    const parsed = parseInner(inner);
    if (!parsed) continue;
    if (start > cursor) {
      segments.push({ kind: "text", text: text.slice(cursor, start) });
    }
    segments.push({
      kind: "blank",
      id: `blank-${blankIndex++}`,
      group: parsed.group,
      answer: parsed.answer,
      hint: parsed.hint,
    });
    cursor = start + raw.length;
  }
  if (cursor < text.length) {
    segments.push({ kind: "text", text: text.slice(cursor) });
  }
  return segments;
}

/** 解析单个 `{{...}}` 内部载荷。 */
function parseInner(inner: string): { group: number; answer: string; hint: string } | null {
  if (!inner) return null;
  const parts = inner.split("::");
  if (parts.length >= 2 && /^c\d+$/i.test(parts[0].trim())) {
    const group = Number.parseInt(parts[0].trim().slice(1), 10) || 1;
    const answer = parts[1].trim();
    const hint = parts.slice(2).join("::").trim();
    return answer ? { group, answer, hint } : null;
  }
  const answer = parts[0].trim();
  const hint = parts.slice(1).join("::").trim();
  return answer ? { group: 1, answer, hint } : null;
}

/** 判断题干中是否包含至少一个有效挖空。 */
export function hasClozeBlank(text: string): boolean {
  return parseClozeSegments(text).some((seg) => seg.kind === "blank");
}

/** 计算题干中下一可用的 cN 挖空编号。 */
export function nextClozeGroup(text: string): number {
  let maxGroup = 0;
  for (const seg of parseClozeSegments(text)) {
    if (seg.kind === "blank" && seg.group > maxGroup) {
      maxGroup = seg.group;
    }
  }
  return maxGroup + 1;
}

/**
 * 将输入框选中区间的文本包裹为 `{{cN::选中文本}}`，返回更新后的文本与新光标位置。
 * 若未选中任何非空文字，则插入 `{{cN::关键词}}` 占位并选中“关键词”方便直接覆盖。
 */
export function wrapSelectionAsCloze(
  text: string,
  from: number,
  to: number,
): { text: string; selectionStart: number; selectionEnd: number } {
  const start = Math.max(0, Math.min(from, text.length));
  const end = Math.max(start, Math.min(to, text.length));
  const group = nextClozeGroup(text);
  const selected = text.slice(start, end).trim();
  const prefix = `{{c${group}::`;
  const content = selected || "关键词";
  const wrapped = `${prefix}${content}}}`;
  const next = `${text.slice(0, start)}${wrapped}${text.slice(end)}`;
  return {
    text: next,
    selectionStart: selected ? start + wrapped.length : start + prefix.length,
    selectionEnd: selected ? start + wrapped.length : start + prefix.length + content.length,
  };
}
