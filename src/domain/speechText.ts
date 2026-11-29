/** 单次送给 DeepSeek TTS 的目标片段上限（低于后端 1,200 字符硬上限，留出安全余量）。 */
export const MAX_SPEECH_CHUNK_CHARS = 900;

/** 一次划选朗读允许的总字符上限，避免误选整篇长文导致过多计费请求。 */
export const MAX_SPEECH_TOTAL_CHARS = 6_000;

/** 分段后的朗读载荷：包含按句切分的文本列表与是否触发总长截断。 */
export interface SpeechChunksResult {
  chunks: string[];
  truncated: boolean;
}

/**
 * 清洗选中的 Markdown 文本，去掉 DeepSeek 无法自然朗读的 QuailCard 专有标记。
 *
 * 契约：只做纯文本归一化，不改写原笔记；保留中英文标点与换行以维持朗读停顿。
 */
export function prepareSpeechText(raw: string): string {
  let text = raw.replace(/\r\n?/g, "\n");
  // 去掉开头的 YAML frontmatter 块，避免朗读属性键名。
  text = text.replace(/^---\n[\s\S]*?\n---(?:\n|$)/, "");
  // 去掉 HTML 注释与 Obsidian 风格注释。
  text = text.replace(/<!--[\s\S]*?-->/g, " ");
  text = text.replace(/%%[\s\S]*?%%/g, " ");
  // 去掉 QuailCard 卡片块锚点（^qc-xxx）。
  text = text.replace(/\^qc-[\w-]+/g, "");
  // 去掉嵌入图片与内嵌双链路径，避免逐字读出文件名。
  text = text.replace(/!\[[^\]]*\]\([^)]*\)/g, " ");
  text = text.replace(/!\[\[[^\]]+\]\]/g, " ");
  // [[目标|别名]] 读别名；[[目标#标题]] 读目标与标题。
  text = text.replace(/\[\[([^\]]+)\]\]/g, (_match, inner: string) => {
    const pipe = inner.indexOf("|");
    if (pipe >= 0) {
      return inner.slice(pipe + 1).trim();
    }
    return inner.replace(/#/g, " ").trim();
  });
  // 普通链接 [标签](url) 只保留标签文本。
  text = text.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  // 去掉荧光高亮、标题井号、引用符号、任务复选框与纯分割线。
  text = text.replace(/==([^=\n]+)==/g, "$1");
  text = text.replace(/^\s*#{1,6}\s+/gm, "");
  text = text.replace(/^\s*(?:>\s*)+/gm, "");
  text = text.replace(/^\s*[-*+]\s+\[[ xX]\]\s+/gm, "");
  text = text.replace(/^\s*(?:[-*_]\s*){3,}$/gm, "");
  // 合并多余空白行，保留段落停顿。
  return text
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .filter(Boolean)
    .join("\n")
    .trim();
}

/** 按句末标点切分单个段落，保留句尾标点以保证朗读语调自然。 */
function splitParagraphSentences(paragraph: string): string[] {
  const parts: string[] = [];
  let buffer = "";
  for (const char of paragraph) {
    buffer += char;
    if ("。！？；.!?;".includes(char)) {
      const trimmed = buffer.trim();
      if (trimmed) parts.push(trimmed);
      buffer = "";
    }
  }
  const rest = buffer.trim();
  if (rest) parts.push(rest);
  return parts;
}

/** 对超出单段上限的超长无标点句子按空白或固定字符硬切，保证不触发后端校验失败。 */
function sliceLongUnit(unit: string, maxChars: number): string[] {
  const chars = Array.from(unit);
  if (chars.length <= maxChars) return [unit];
  const slices: string[] = [];
  let start = 0;
  while (start < chars.length) {
    let end = Math.min(start + maxChars, chars.length);
    if (end < chars.length) {
      let space = end;
      while (space > start + Math.floor(maxChars * 0.6) && chars[space - 1] !== " ") {
        space--;
      }
      if (chars[space - 1] === " ") {
        end = space;
      }
    }
    const piece = chars.slice(start, end).join("").trim();
    if (piece) slices.push(piece);
    start = end;
  }
  return slices;
}

/**
 * 将清洗后的文本按段落与句边界切分为可连续合成的朗读片段。
 *
 * 契约：每个返回片段字符数严格 <= maxChars，总字符数超过 MAX_SPEECH_TOTAL_CHARS 时截断并标注 truncated。
 */
export function splitSpeechChunks(
  raw: string,
  maxChars = MAX_SPEECH_CHUNK_CHARS,
  maxTotal = MAX_SPEECH_TOTAL_CHARS,
): SpeechChunksResult {
  const cleaned = prepareSpeechText(raw);
  if (!cleaned) return { chunks: [], truncated: false };

  const allChars = Array.from(cleaned);
  let truncated = false;
  let working = cleaned;
  if (allChars.length > maxTotal) {
    working = allChars.slice(0, maxTotal).join("").trim();
    truncated = true;
  }

  const units: string[] = [];
  for (const paragraph of working.split("\n")) {
    const trimmed = paragraph.trim();
    if (!trimmed) continue;
    for (const sentence of splitParagraphSentences(trimmed)) {
      units.push(...sliceLongUnit(sentence, maxChars));
    }
  }

  const chunks: string[] = [];
  let current = "";
  for (const unit of units) {
    if (!current) {
      current = unit;
      continue;
    }
    const separator = /[。！？；]$/.test(current) ? "" : " ";
    const candidate = `${current}${separator}${unit}`;
    if (Array.from(candidate).length <= maxChars) {
      current = candidate;
    } else {
      chunks.push(current);
      current = unit;
    }
  }
  if (current) chunks.push(current);
  return { chunks, truncated };
}
