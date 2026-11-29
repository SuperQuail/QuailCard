import type { DictionaryEntry } from "./types";

/**
 * ECDICT 词典元数据纯解析：词形变化、星级/核心词标签与自然释义格式化。
 *
 * 契约：所有字段均可缺失（null/空串），解析器永不抛错，供单词组编辑、
 * 认词卡片与笔记划词查词浮窗复用。
 */

export interface ExchangeItem {
  code: string;
  label: string;
  value: string;
}

const EXCHANGE_LABELS: Record<string, string> = {
  p: "过去式",
  d: "过去分词",
  i: "现在分词",
  "3": "第三人称",
  s: "复数",
  r: "比较级",
  t: "最高级",
  "0": "原形",
};

/**
 * 解析 ECDICT exchange 字段（如 `p:went/d:gone/i:going/3:goes`）为可读词形列表。
 * 忽略未知编码（如 `1:p` 仅说明原形来源）和空值。
 */
export function parseExchange(exchange: string | null | undefined): ExchangeItem[] {
  if (!exchange) return [];
  const items: ExchangeItem[] = [];
  for (const part of exchange.split("/")) {
    const colon = part.indexOf(":");
    if (colon <= 0) continue;
    const code = part.slice(0, colon).trim();
    const value = part.slice(colon + 1).trim();
    const label = EXCHANGE_LABELS[code];
    if (!label || !value) continue;
    items.push({ code, label, value });
  }
  return items;
}

/**
 * 将 ECDICT 的 translation 字段格式化为适合直接填入「释义」框的清晰文本。
 * ECDICT 多条释义通常以字面量 `\n` 或真实换行分隔，统一规整为紧凑换行文本。
 */
export function formatDictionaryMeaning(translation: string | null | undefined): string {
  if (!translation) return "";
  return translation
    .replace(/\\n/g, "\n")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .join("\n");
}

/** 提取词典重要度徽标：柯林斯星级、牛津 3000 核心词与高频词频排名。 */
export function extractDictionaryBadges(entry: DictionaryEntry | null | undefined): string[] {
  if (!entry) return [];
  const badges: string[] = [];
  if (entry.oxford && entry.oxford > 0) {
    badges.push("牛津 3000");
  }
  if (entry.collins && entry.collins > 0) {
    const stars = Math.min(5, Math.max(1, Math.round(entry.collins)));
    badges.push(`柯林斯 ${"★".repeat(stars)}`);
  }
  const rank = entry.frq && entry.frq > 0 ? entry.frq : (entry.bnc && entry.bnc > 0 ? entry.bnc : null);
  if (rank !== null) {
    badges.push(`词频 #${rank}`);
  }
  return badges;
}

/**
 * 判断划选文本是否适合作为英文词典查词目标（单词或短语，避免把整段中文或代码拿去查词）。
 * 允许英文字母、空格、连字符与撇号，长度 1~48 且至少包含 2 个英文字母。
 */
export function normalizeLookupCandidate(text: string): string | null {
  const cleaned = text.trim().replace(/^[\s"'`“”‘’([{\<.,;:!?]+|[\s"'`“”‘’)\]}>.,;:!?]+$/g, "");
  if (!cleaned || cleaned.length > 48) return null;
  if (!/^[A-Za-z][A-Za-z\s'-]*[A-Za-z]$/.test(cleaned)) return null;
  const normalized = cleaned.replace(/\s+/g, " ");
  if (normalized.split(" ").length > 4) return null;
  return normalized;
}
