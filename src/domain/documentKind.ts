/**
 * 文档类型：同一 Vault 里并存的三种用户文件（Markdown 笔记、.qword 单词组、.qdeck 独立卡组）。
 *
 * 判定规则集中在扩展名上，后端 vaultfs/documents.rs 与这里必须给出相同结果：
 * 大小写不敏感，其它扩展名一律按 Markdown 处理（与历史数据一致）。
 */
export type DocumentKind = "markdown" | "wordGroup" | "cardDeck";

/** Markdown 笔记扩展名。 */
export const MARKDOWN_EXTENSION = ".md";

/** 单词组扩展名：JSON 文件，标题即文件名去该后缀。 */
export const WORD_GROUP_EXTENSION = ".qword";

/** 独立卡组扩展名：JSON 文件，不依赖笔记，按页维护问答/填空卡片。 */
export const CARD_DECK_EXTENSION = ".qdeck";

/** 路径的文档类型；未知后缀按 Markdown 处理。 */
export function documentKindOf(path: string): DocumentKind {
  const lower = path.toLowerCase();
  if (lower.endsWith(WORD_GROUP_EXTENSION)) return "wordGroup";
  if (lower.endsWith(CARD_DECK_EXTENSION)) return "cardDeck";
  return "markdown";
}

/** 是否为单词组文件。 */
export function isWordGroupPath(path: string): boolean {
  return documentKindOf(path) === "wordGroup";
}

/** 是否为独立卡组文件。 */
export function isCardDeckPath(path: string): boolean {
  return documentKindOf(path) === "cardDeck";
}

/** 是否为结构化卡组类文件（.qword 或 .qdeck，卡片均由文档派生）。 */
export function isStructuredDeckPath(path: string): boolean {
  return documentKindOf(path) !== "markdown";
}

/** 路径的文档扩展名（带点）；未知扩展名返回空串，用于改名时保留原类型。 */
export function documentExtensionOf(path: string): string {
  const lower = path.toLowerCase();
  if (lower.endsWith(WORD_GROUP_EXTENSION)) return WORD_GROUP_EXTENSION;
  if (lower.endsWith(CARD_DECK_EXTENSION)) return CARD_DECK_EXTENSION;
  if (lower.endsWith(MARKDOWN_EXTENSION)) return MARKDOWN_EXTENSION;
  return "";
}

/** 去掉路径末尾的已知文档扩展名；未知扩展名原样保留，大小写不敏感。 */
export function stripDocumentExtension(path: string): string {
  const extension = documentExtensionOf(path);
  return extension ? path.slice(0, -extension.length) : path;
}

/** 路径对应的标题：取最后一段并去掉文档扩展名。 */
export function documentTitleOf(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  return stripDocumentExtension(name);
}
