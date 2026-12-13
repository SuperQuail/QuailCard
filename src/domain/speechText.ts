/** 单次送给 DeepSeek TTS 的目标片段上限（低于后端 1,200 字符硬上限，留出安全余量）。 */
export const MAX_SPEECH_CHUNK_CHARS = 900;

/** 每次确认允许朗读的字符上限，避免误选整篇长文导致过多计费请求。 */
export const MAX_SPEECH_TOTAL_CHARS = 6_000;

/** 分段后的朗读载荷：包含按句切分的文本列表与尚未授权合成的余文。 */
export interface SpeechChunksResult {
  chunks: string[];
  truncated: boolean;
  remainder: string;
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

/** 仅清洗一次笔记；聊天正文与续读余文已经是纯文本。 */
export function splitSpeechChunks(
  raw: string,
  maxChars = MAX_SPEECH_CHUNK_CHARS,
  maxTotal = MAX_SPEECH_TOTAL_CHARS,
  plainText = false,
): SpeechChunksResult {
  const text = plainText ? raw.trim() : prepareSpeechText(raw);
  const limit = Math.min(MAX_SPEECH_CHUNK_CHARS, Math.max(1, Math.floor(maxChars) || 1));
  const budget = Math.min(MAX_SPEECH_TOTAL_CHARS, Math.max(1, Math.floor(maxTotal) || 1));
  // 按 Unicode 码点切分，按 UTF-16 偏移保存尾部，不为整篇长文创建字符数组。
  const chars: string[] = [];
  let offset = 0;
  for (const char of text) {
    chars.push(char);
    offset += char.length;
    if (chars.length === budget) break;
  }
  const remainder = text.slice(offset).trimStart();
  const chunks: string[] = [];
  let start = 0;
  while (start < chars.length) {
    const bound = Math.min(chars.length, start + limit);
    let end = bound;
    let sentence = 0;
    let space = 0;
    for (let i = start; i < bound; i++) {
      const char = chars[i];
      if (char === "\n" || char === "\r") {
        end = i + 1;
        break;
      }
      if (/[。！？；!?;]/.test(char) || (char === "." && !/\d/.test(chars[i + 1] ?? ""))) sentence = i + 1;
      if (/\s/.test(char)) space = i + 1;
      // 同段短句合并合成，超长时优先在句末、其次在词间切开。
      if (i + 1 === bound && bound < chars.length && !/\s/.test(chars[bound])) {
        end = sentence || space || bound;
      }
    }
    const chunk = chars.slice(start, end).join("").trim();
    if (chunk) chunks.push(chunk);
    start = end;
  }
  return { chunks, truncated: Boolean(remainder), remainder };
}
