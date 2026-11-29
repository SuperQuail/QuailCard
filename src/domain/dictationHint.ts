/**
 * 单词听写助记纯函数：例句自动挖空（含常见英文屈折变化）与渐进首尾字母提示。
 *
 * 契约：不依赖 DOM 或外部状态；所有正则按纯字面量转义，避免特殊字符注入。
 */

export interface ExampleSegment {
  text: string;
  masked: boolean;
}

/** 转义正则特殊字符。 */
function escapeRegex(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** 为单个英文词生成常见规则词形（复数、过去式、进行时、比较级等）用于例句挖空。 */
function expandInflections(word: string): string[] {
  const lower = word.trim().toLowerCase();
  const forms = new Set<string>([lower]);
  if (!/^[a-z]{3,}$/.test(lower)) {
    return [...forms];
  }
  forms.add(`${lower}s`);
  forms.add(`${lower}es`);
  forms.add(`${lower}ed`);
  forms.add(`${lower}ing`);
  forms.add(`${lower}er`);
  forms.add(`${lower}est`);
  forms.add(`${lower}ly`);
  if (lower.endsWith("e")) {
    const stem = lower.slice(0, -1);
    forms.add(`${lower}d`);
    forms.add(`${lower}r`);
    forms.add(`${stem}ing`);
  }
  if (lower.endsWith("y") && !/[aeiou]y$/.test(lower)) {
    const stem = lower.slice(0, -1);
    forms.add(`${stem}ies`);
    forms.add(`${stem}ied`);
    forms.add(`${stem}ier`);
    forms.add(`${stem}iest`);
    forms.add(`${stem}ily`);
  }
  if (/[aeiou][^aeiouwxy]$/.test(lower)) {
    const doubled = `${lower}${lower[lower.length - 1]}`;
    forms.add(`${doubled}ed`);
    forms.add(`${doubled}ing`);
    forms.add(`${doubled}er`);
    forms.add(`${doubled}est`);
  }
  return [...forms];
}

/**
 * 将例句中出现的目标单词（及别名、常见屈折变化）切分为普通片段与挖空片段。
 * 揭示前挖空片段展示为下划线空白，揭示后可原位高亮还原。
 */
export function maskWordInExample(example: string, word: string, aliases: string[] = []): ExampleSegment[] {
  const trimmedExample = example.trim();
  if (!trimmedExample) return [];
  const candidates = new Set<string>();
  for (const term of [word, ...aliases]) {
    const cleaned = term.trim();
    if (!cleaned) continue;
    for (const form of expandInflections(cleaned)) {
      candidates.add(form);
    }
  }
  if (candidates.size === 0) {
    return [{ text: trimmedExample, masked: false }];
  }
  const sorted = [...candidates].sort((left, right) => right.length - left.length);
  const pattern = new RegExp(`(?<![A-Za-z])(?:${sorted.map(escapeRegex).join("|")})(?![A-Za-z])`, "gi");
  const segments: ExampleSegment[] = [];
  let cursor = 0;
  for (const match of trimmedExample.matchAll(pattern)) {
    const start = match.index ?? 0;
    const text = match[0];
    if (start > cursor) {
      segments.push({ text: trimmedExample.slice(cursor, start), masked: false });
    }
    segments.push({ text, masked: true });
    cursor = start + text.length;
  }
  if (cursor < trimmedExample.length) {
    segments.push({ text: trimmedExample.slice(cursor), masked: false });
  }
  return segments;
}

/** 判断单个字符是否为英文字母。 */
function isLetter(char: string): boolean {
  return /[A-Za-z]/.test(char);
}

/** 为单个英文词生成按级别递进的骨架提示；保留至少一个隐藏字母以维持回忆挑战。 */
function maskSingleToken(token: string, level: number): string {
  const chars = [...token];
  const letterIndices = chars.reduce<number[]>((acc, ch, idx) => {
    if (isLetter(ch)) acc.push(idx);
    return acc;
  }, []);
  const total = letterIndices.length;
  if (total === 0) return token;
  if (total === 1) return "_";

  const visible = new Set<number>();
  visible.add(letterIndices[0]);
  if (total >= 3) {
    visible.add(letterIndices[total - 1]);
  }
  // 第 2 级起逐步多揭示中间字母，但总隐藏数至少保留 1 个。
  const extra = Math.min(Math.max(0, level - 1), Math.max(0, total - visible.size - 1));
  for (let i = 1; i <= extra; i += 1) {
    visible.add(letterIndices[i]);
  }
  return chars.map((ch, idx) => (isLetter(ch) ? (visible.has(idx) ? ch : "_") : ch)).join(" ");
}

/**
 * 构建渐进式拼写提示（如 `a _ _ _ _ _ n (7)`）。
 * level <= 0 返回空串；多词短语逐词提示，单词末尾附带字母数。
 */
export function buildWordHint(word: string, level: number): string {
  const trimmed = word.trim();
  if (level <= 0 || !trimmed) return "";
  const tokens = trimmed.split(/\s+/);
  const masked = tokens.map((token) => maskSingleToken(token, level)).join("   ");
  const letterCount = [...trimmed].filter(isLetter).length;
  return letterCount > 0 ? `${masked}  (${letterCount})` : masked;
}
