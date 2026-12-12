import { normalizeLookupCandidate } from "./dictionaryMeta";

/**
 * 划词选区的纯规则：笔记编辑器与 Agent 正文共用同一套分类、例句提取、
 * 浮条定位与追问草稿规则，组件只负责取选区与展示。
 *
 * 契约：所有函数不触碰 DOM、不抛错；输入为原始选区文本与几何数值。
 */

/** 选区语义分类：决定浮条上出现哪些操作。 */
export type SelectionKind = "word" | "phrase" | "sentence" | "paragraph" | "chinese";

/** 浮条可用操作集合；未列出的操作不渲染按钮。 */
export interface SelectionActions {
  /** 查词（ECDICT） */
  lookup: boolean;
  /** 朗读 / 发音 */
  speak: boolean;
  /** 收词（加入单词组） */
  collect: boolean;
  /** 翻译 */
  translate: boolean;
  /** 解释（作为问题背景填入草稿） */
  explain: boolean;
  /** 追问（作为问题背景填入草稿） */
  followUp: boolean;
  /** 复制 */
  copy: boolean;
}

/** 追问草稿意图：解释与追问的措辞不同，原始消息内容始终保持不变。 */
export type AskIntent = "explain" | "followUp";

/** 选区几何：只取定位需要的四条边。 */
export interface SelectionRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/** 视口尺寸。 */
export interface ViewportSize {
  width: number;
  height: number;
}

/** 浮条落位：x 为水平中心，y 为锚点（above 时为浮条底边，below 时为顶边）。 */
export interface BarPlacement {
  x: number;
  y: number;
  below: boolean;
}

/** 浮条定位参数：与笔记页现有手感一致，Agent 侧可按按钮数量放宽半宽。 */
export interface BarOptions {
  halfWidth?: number;
  gap?: number;
  minTop?: number;
  barHeight?: number;
  margin?: number;
}

/** 面板落位：左上角坐标。 */
export interface PanelPlacement {
  left: number;
  top: number;
}

/** 各类选区对应的操作表；与计划文档第 3.1 节的表格一一对应。 */
const ACTIONS: Record<SelectionKind, SelectionActions> = {
  word: { lookup: true, speak: true, collect: true, translate: false, explain: true, followUp: false, copy: false },
  phrase: { lookup: true, speak: true, collect: false, translate: true, explain: true, followUp: false, copy: false },
  sentence: { lookup: false, speak: true, collect: false, translate: true, explain: true, followUp: false, copy: false },
  paragraph: { lookup: false, speak: false, collect: false, translate: true, explain: true, followUp: false, copy: true },
  chinese: { lookup: false, speak: false, collect: false, translate: false, explain: true, followUp: true, copy: true },
};

/** 中日韩表意文字与全角标点：命中即视为中文知识点，不走英文查词与朗读。 */
const CJK_PATTERN = /[\u3000-\u303f\u3400-\u9fff\uf900-\ufaff\uff00-\uffef]/;

/** 句末终止符：例句提取时向前后扩展到最近的边界。 */
const TERMINATORS = ".!?\n";

/** 单行文本超过该长度即按段落处理，避免把长句送去朗读或查词。 */
const SENTENCE_MAX_LENGTH = 280;

/**
 * 判断选区语义分类；空白选区返回 null（调用方据此收起浮条）。
 * 英文单词/短语以 ECDICT 查词候选规则为准，中文优先于英文判定。
 */
export function classifySelection(raw: string): SelectionKind | null {
  const text = raw.trim();
  if (!text) return null;
  if (CJK_PATTERN.test(text)) {
    // 多段或超长的中文按段落处理：这类选区更需要整段翻译而不是追问。
    return text.includes("\n") || text.length > SENTENCE_MAX_LENGTH ? "paragraph" : "chinese";
  }
  const candidate = normalizeLookupCandidate(text);
  if (candidate) {
    // 以句末标点收尾的多词选区按句子处理：它更像一句话而不是可查的短语。
    if (candidate.includes(" ") && /[.!?]$/.test(text)) return "sentence";
    return candidate.includes(" ") ? "phrase" : "word";
  }
  if (text.includes("\n") || text.length > SENTENCE_MAX_LENGTH) return "paragraph";
  return "sentence";
}

/** 读取某类选区可用的操作集合。 */
export function selectionActions(kind: SelectionKind): SelectionActions {
  return ACTIONS[kind];
}

/**
 * 从选区所在回复正文中提取包含选区的原句，作为查词的可选例句。
 * 找不到选区或原句并不比选区长时返回空串，调用方按“无例句”处理。
 */
export function extractExampleSentence(containerText: string, selected: string, maxLength = 240): string {
  const needle = selected.trim();
  if (!needle || !containerText) return "";
  const index = containerText.indexOf(needle);
  if (index === -1) return "";
  let start = index;
  while (start > 0 && !TERMINATORS.includes(containerText[start - 1])) start -= 1;
  let end = index + needle.length;
  while (end < containerText.length && !TERMINATORS.includes(containerText[end])) end += 1;
  if (end < containerText.length) end += 1;
  const sentence = containerText.slice(start, end).replace(/\s+/g, " ").trim();
  return sentence.length > needle.length ? sentence.slice(0, maxLength) : "";
}

/**
 * 计算划词浮条落位：水平居中并夹在视口内；上方空间不足时改放到选区下方，
 * 保证按钮永远可点。默认参数与笔记页现有手感保持一致。
 */
export function clampSelectionBarPosition(
  rect: SelectionRect,
  viewport: ViewportSize,
  options: BarOptions = {},
): BarPlacement {
  const { halfWidth = 120, gap = 12, minTop = 64, barHeight = 40, margin = 8 } = options;
  const center = (rect.left + rect.right) / 2;
  const minX = margin + halfWidth;
  const maxX = Math.max(minX, viewport.width - margin - halfWidth);
  const x = Math.min(Math.max(center, minX), maxX);
  const above = rect.top - gap;
  if (above >= minTop) return { x, y: above, below: false };
  const below = Math.min(rect.bottom + gap, Math.max(minTop, viewport.height - barHeight - margin));
  return { x, y: below, below: true };
}

/**
 * 计算独立浮窗（翻译结果）落位：优先放在锚点下方，下方空间不足时翻到上方，
 * 左右同样夹在视口内，避免贴边溢出。
 */
export function clampPanelPosition(
  anchor: { x: number; y: number },
  viewport: ViewportSize,
  size: { width: number; height: number },
  margin = 12,
): PanelPlacement {
  const left = Math.min(
    Math.max(margin, anchor.x - size.width / 2),
    Math.max(margin, viewport.width - size.width - margin),
  );
  const belowTop = anchor.y + margin;
  const top = belowTop + size.height <= viewport.height - margin
    ? belowTop
    : Math.max(margin, anchor.y - size.height - margin);
  return { left, top };
}

/**
 * 生成填入草稿的解释/追问文案：选区只作为问题背景，压缩空白并限长，
 * 不改写原消息正文。
 */
export function composeAskDraft(intent: AskIntent, text: string, maxLength = 600): string {
  const clipped = text.trim().replace(/\s+/g, " ").slice(0, maxLength);
  return intent === "explain"
    ? `请解释这段内容：\n「${clipped}」`
    : `关于这段内容，我想追问：\n「${clipped}」\n我的问题是：`;
}
