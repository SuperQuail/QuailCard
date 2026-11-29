import { describe, expect, test } from "vitest";
import { extractDictionaryBadges, formatDictionaryMeaning, normalizeLookupCandidate, parseExchange } from "./dictionaryMeta";
import type { DictionaryEntry } from "./types";

describe("ECDICT 词典元数据解析", () => {
  test("解析词形变化 exchange 为中文标签列表并忽略元标记", () => {
    expect(parseExchange("p:went/d:gone/i:going/3:goes/1:p")).toEqual([
      { code: "p", label: "过去式", value: "went" },
      { code: "d", label: "过去分词", value: "gone" },
      { code: "i", label: "现在分词", value: "going" },
      { code: "3", label: "第三人称", value: "goes" },
    ]);
    expect(parseExchange(null)).toEqual([]);
  });

  test("规整字面量 \\n 与多余空白为清爽多行释义", () => {
    expect(formatDictionaryMeaning("n. 苹果\\n vt. 给…加苹果\n  ")).toBe("n. 苹果\nvt. 给…加苹果");
    expect(formatDictionaryMeaning("")).toBe("");
  });

  test("提取牛津核心、柯林斯星级与词频徽标", () => {
    const entry: DictionaryEntry = {
      word: "ephemeral",
      phonetic: "ɪˈfemərəl",
      translation: "a. 短暂的",
      definition: null,
      pos: null,
      collins: 3,
      oxford: 1,
      bnc: 15628,
      frq: 14116,
      exchange: null,
    };
    expect(extractDictionaryBadges(entry)).toEqual(["牛津 3000", "柯林斯 ★★★", "词频 #14116"]);
  });

  test("划词候选只接受合法英文词或短语并剥离首尾标点", () => {
    expect(normalizeLookupCandidate("  (ephemeral), ")).toBe("ephemeral");
    expect(normalizeLookupCandidate("look   up.")).toBe("look up");
    expect(normalizeLookupCandidate("Java 虚拟机")).toBeNull();
    expect(normalizeLookupCandidate("this sentence has way too many words to lookup")).toBeNull();
  });
});
