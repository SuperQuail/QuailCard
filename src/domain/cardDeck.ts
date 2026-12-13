import { hasClozeBlank } from "./cloze";

/**
 * 独立卡组（.qdeck）前端领域模型：解析、校验、序列化与完整度判断。
 *
 * 契约与后端 src-tauri/src/card_deck.rs 保持同构：formatVersion=1，
 * 读容忍未知字段与缺字段，高于当前版本报错拒开。
 */

export const CARD_DECK_FORMAT_VERSION = 1;
export const CARD_DECK_MAX_PAGES = 5000;

export const CARD_DECK_LIMITS = {
  front: 2000,
  back: 8000,
  detail: 500,
  rubricItems: 20,
  rubricChars: 300,
} as const;

export type DeckCardKind = "qa" | "cloze";

export interface DeckCardEntry {
  id: string;
  archived?: boolean;
  trashed?: boolean;
  kind: DeckCardKind;
  front: string;
  back: string;
  detail: string;
  rubric: string[];
}

export interface CardDeckDocument {
  formatVersion: number;
  cards: DeckCardEntry[];
}

export type CardDeckParseResult =
  | { ok: true; document: CardDeckDocument }
  | { ok: false; error: string };

/** 新建一张空白卡片页。 */
export function createDeckEntry(kind: DeckCardKind = "qa"): DeckCardEntry {
  return { id: crypto.randomUUID(), kind, front: "", back: "", detail: "", rubric: [] };
}

/** 判断卡片页是否完整（可物化为复习卡）。 */
export function isDeckEntryComplete(entry: DeckCardEntry): boolean {
  const front = entry.front.trim();
  if (!front) return false;
  if (entry.kind === "cloze") return hasClozeBlank(front);
  return entry.back.trim().length > 0;
}

/** 宽容解析 .qdeck JSON 文本，版本过高或非法 JSON 返回可读错误。 */
export function parseCardDeck(content: string): CardDeckParseResult {
  let raw: unknown;
  try {
    raw = JSON.parse(content);
  } catch {
    return { ok: false, error: "卡组文件不是有效的 JSON，已以只读方式打开" };
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ok: false, error: "卡组文件根结构无效" };
  }
  const obj = raw as Record<string, unknown>;
  const version = obj.formatVersion === undefined || obj.formatVersion === null
    ? CARD_DECK_FORMAT_VERSION
    : obj.formatVersion;
  if (typeof version !== "number" || !Number.isInteger(version)) {
    return { ok: false, error: "卡组文件的 formatVersion 必须是整数" };
  }
  if (version > CARD_DECK_FORMAT_VERSION) {
    return { ok: false, error: "该卡组由更新版本的 QuailCard 创建，请先升级应用" };
  }
  const list = Array.isArray(obj.cards) ? obj.cards : [];
  const cards: DeckCardEntry[] = [];
  for (const item of list) {
    if (!item || typeof item !== "object" || Array.isArray(item)) continue;
    const rec = item as Record<string, unknown>;
    const id = typeof rec.id === "string" && rec.id.trim() ? rec.id.trim() : crypto.randomUUID();
    const kind: DeckCardKind = rec.kind === "cloze" ? "cloze" : "qa";
    const front = typeof rec.front === "string" ? rec.front : "";
    const back = typeof rec.back === "string" ? rec.back : "";
    const detail = typeof rec.detail === "string" ? rec.detail : "";
    const rubric = Array.isArray(rec.rubric)
      ? rec.rubric.filter((point): point is string => typeof point === "string")
      : [];
    if ((rec.archived !== undefined && typeof rec.archived !== "boolean")
      || (rec.trashed !== undefined && typeof rec.trashed !== "boolean")) {
      return { ok: false, error: "页面归档或回收站标记无效，已转为只读。" };
    }
    cards.push({
      id,
      ...(rec.archived === true ? { archived: true } : {}),
      ...(rec.trashed === true ? { trashed: true } : {}),
      kind, front, back, detail, rubric,
    });
  }
  return { ok: true, document: { formatVersion: CARD_DECK_FORMAT_VERSION, cards } };
}

/** 序列化为磁盘统一 JSON 格式（2 空格缩进 + 末尾换行，与后端一致）。 */
export function serializeCardDeck(document: CardDeckDocument): string {
  const cards = document.cards.map((page) => ({
    ...page,
    archived: page.archived || undefined,
    trashed: page.trashed || undefined,
  }));
  return `${JSON.stringify({ formatVersion: CARD_DECK_FORMAT_VERSION, cards }, null, 2)}\n`;
}
