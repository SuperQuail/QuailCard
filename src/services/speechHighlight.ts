/** 用 CSS 自定义高亮跟随朗读，不改正文 DOM、浏览器选区或聊天历史。 */
export interface SpeechHighlight {
  show(chunks: readonly string[], index: number): void;
  clear(): void;
}

const marker = "quailcard-speaking";

/** 将浏览器选区限制到相交的文字节点，跨段落、粗体和链接时保留原始边界。 */
function* textNodes(range: Range) {
  const root = range.commonAncestorContainer;
  const cursor = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let node: Node | null = root.nodeType === Node.TEXT_NODE ? root : cursor.nextNode();
  while (node) {
    if (range.intersectsNode(node)) {
      const from = node === range.startContainer ? range.startOffset : 0;
      const to = node === range.endContainer ? range.endOffset : (node as Text).length;
      yield { node: node as Text, from, to };
    }
    node = cursor.nextNode();
  }
}

/** 视图换行可能来自块边界，逐个非空白字符对齐。本批只缓存最多 6,000 字对应的范围。 */
function* letters(range: Range) {
  for (const { node, from, to } of textNodes(range)) {
    for (let offset = from; offset < to; offset++) {
      const char = node.data[offset];
      if (!/\s/.test(char)) yield { node, offset, char };
    }
  }
}

/** 调用方保留原文本作播放器兜底。环境不支持或正文被重排时，宁可不标也不标错段。 */
export function speechHighlight(range: Range): SpeechHighlight | undefined {
  if (typeof CSS === "undefined" || !CSS.highlights || typeof Highlight === "undefined") return;
  const source = letters(range);
  let batch: readonly string[] | undefined;
  let ranges: Range[] = [];
  let valid = true;
  let current: Highlight | undefined;

  /** 按顺序建立范围，重复句子与上、下一段跳转不需要重新搜索原文。 */
  function align(chunks: readonly string[]) {
    ranges = [];
    for (const chunk of chunks) {
      const part = document.createRange();
      const compact = chunk.replace(/\s/g, "");
      for (let i = 0; i < compact.length; i++) {
        const point = source.next();
        if (point.done || point.value.char !== compact[i]) { valid = false; return; }
        const { node, offset } = point.value;
        if (i === 0) part.setStart(node, offset);
        if (i === compact.length - 1) part.setEnd(node, offset + 1);
      }
      ranges.push(part);
    }
  }

  /** 销毁旧会话不能擦掉刚开始的新高亮。 */
  function clear() {
    if (current && CSS.highlights.get(marker) === current) CSS.highlights.delete(marker);
    current = undefined;
  }

  /** API 是渐进增强，WebView 的选区失效不应中断音频。 */
  function show(chunks: readonly string[], index: number) {
    clear();
    if (!valid) return;
    try {
      if (batch !== chunks) { batch = chunks; align(chunks); }
      const part = ranges[index];
      if (!valid || !part?.startContainer.isConnected || part.toString().replace(/\s/g, "") !== chunks[index].replace(/\s/g, "")) return;
      current = new Highlight(part);
      CSS.highlights.set(marker, current);
    } catch { valid = false; }
  }
  return { show, clear };
}
