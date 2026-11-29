import { describe, expect, test } from "vitest";
import { buildWordHint, maskWordInExample } from "./dictationHint";

describe("听写助记纯函数", () => {
  test("例句自动挖空目标单词及其常见屈折变化并保留标点", () => {
    const segments = maskWordInExample("He decided to abandon the plan after abandoning hope.", "abandon");
    const masked = segments.filter((seg) => seg.masked).map((seg) => seg.text);
    expect(masked).toEqual(["abandon", "abandoning"]);
    expect(segments.map((seg) => seg.text).join("")).toBe("He decided to abandon the plan after abandoning hope.");
  });

  test("支持多词短语与别名挖空，不误伤包含子串的其他单词", () => {
    const segments = maskWordInExample("A cat sat on the caterpillar while giving up.", "cat", ["give up"]);
    const masked = segments.filter((seg) => seg.masked).map((seg) => seg.text);
    expect(masked).toEqual(["cat"]);
  });

  test("处理以 e / y 结尾的词形变化挖空", () => {
    const segments = maskWordInExample("She applied early and is applying again.", "apply");
    expect(segments.filter((seg) => seg.masked).map((seg) => seg.text)).toEqual(["applied", "applying"]);
  });

  test("渐进式首尾字母提示逐级展开且始终保留至少一个未知字母", () => {
    expect(buildWordHint("abandon", 0)).toBe("");
    expect(buildWordHint("abandon", 1)).toBe("a _ _ _ _ _ n  (7)");
    expect(buildWordHint("abandon", 2)).toBe("a b _ _ _ _ n  (7)");
    expect(buildWordHint("abandon", 99)).toBe("a b a n d _ n  (7)");
  });

  test("极短单词与多词短语也能生成稳定提示", () => {
    expect(buildWordHint("go", 1)).toBe("g _  (2)");
    expect(buildWordHint("give up", 1)).toBe("g _ _ e   u _  (6)");
  });
});
