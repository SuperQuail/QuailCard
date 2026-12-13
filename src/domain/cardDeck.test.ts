import { describe, expect, test } from "vitest";
import { createDeckEntry, isDeckEntryComplete, parseCardDeck, serializeCardDeck } from "./cardDeck";

describe("独立卡组（.qdeck）领域模型", () => {
  test("编辑后保留归档和回收站标记，普通页省略标记", () => {
    const parsed = parseCardDeck(JSON.stringify({ cards: [
      { id: "a", archived: true }, { id: "b", trashed: true }, { id: "c", trashed: false },
    ] }));
    expect(parsed.ok).toBe(true);
    if (!parsed.ok) return;
    parsed.document.cards[0].front = "new";
    const pages = JSON.parse(serializeCardDeck(parsed.document)).cards;
    expect(pages[0].archived).toBe(true);
    expect(pages[1].trashed).toBe(true);
    expect(pages[2]).not.toHaveProperty("trashed");
  });

  test("解析并往返序列化问答卡与挖空卡，容忍未知字段与缺省字段", () => {
    const parsed = parseCardDeck(JSON.stringify({
      cards: [
        { id: "c1", front: "什么是 CAS？", back: "比较并交换", extra: 1 },
        { id: "c2", kind: "cloze", front: "HashMap 扩容为原来的 {{c1::2倍}}" },
      ],
    }));
    expect(parsed.ok).toBe(true);
    if (!parsed.ok) return;
    expect(parsed.document.cards[0].kind).toBe("qa");
    expect(isDeckEntryComplete(parsed.document.cards[0])).toBe(true);
    expect(isDeckEntryComplete(parsed.document.cards[1])).toBe(true);
    expect(isDeckEntryComplete(createDeckEntry("cloze"))).toBe(false);

    const text = serializeCardDeck(parsed.document);
    expect(text.endsWith("\n")).toBe(true);
    expect(parseCardDeck(text)).toEqual(parsed);
  });

  test("高版本触发熔断错误提示", () => {
    const parsed = parseCardDeck('{"formatVersion":9,"cards":[]}');
    expect(parsed.ok).toBe(false);
    if (!parsed.ok) expect(parsed.error).toContain("更新版本");
  });
});
