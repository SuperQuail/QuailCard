import { describe, expect, test } from "vitest";
import type { NoteSummary } from "../../domain/types";
import {
  applyMention,
  buildMentionCandidates,
  detectMention,
  folderPathsOf,
  matchMentionCandidates,
  mentionKindOf,
  mentionLabelOf,
  mentionScore,
  nextSelectedPaths,
  parentPathOf,
  pushRecentPath,
  removedSelectedPaths,
} from "./agentMentionCandidates";

/** 构造最小笔记摘要：候选只关心路径。 */
function note(path: string): NoteSummary {
  return { path, title: path, tagsJson: "[]", aliases: [], cardCount: 0, dueCount: 0, mtime: 1 };
}

describe("@ 引用候选纯函数", () => {
  test("候选覆盖 .md / .qword / .qdeck，并由路径推导文件夹", () => {
    const candidates = buildMentionCandidates([note("学习/英语/语法.md"), note("单词组/四级.qword"), note("卡组/听力.qdeck"), note("顶层.md")]);
    expect(candidates.map(item => item.path)).toEqual([
      "单词组/",
      "单词组/四级.qword",
      "卡组/",
      "卡组/听力.qdeck",
      "学习/",
      "学习/英语/",
      "学习/英语/语法.md",
      "顶层.md",
    ]);
    expect(candidates.find(item => item.path === "学习/英语/")?.kind).toBe("folder");
    expect(candidates.find(item => item.path === "单词组/四级.qword")?.kind).toBe("wordGroup");
    expect(candidates.find(item => item.path === "卡组/听力.qdeck")?.kind).toBe("cardDeck");
    expect(candidates.find(item => item.path === "顶层.md")?.kind).toBe("note");
  });

  test("文件夹只推导到祖先目录，重复路径只出现一次", () => {
    expect(folderPathsOf([note("a/b/c.md"), note("a/b/d.md"), note("a/e.md")])).toEqual(["a/", "a/b/"]);
    expect(buildMentionCandidates([note("a.md"), note("a.md")]).filter(item => item.path === "a.md")).toHaveLength(1);
    expect(folderPathsOf([note("顶层.md")])).toEqual([]);
  });

  test("显示名与父目录用于区分同名文件", () => {
    expect(mentionLabelOf("学习/英语/语法.md")).toBe("语法.md");
    expect(mentionLabelOf("学习/英语/")).toBe("英语");
    expect(parentPathOf("学习/英语/语法.md")).toBe("学习/英语/");
    expect(parentPathOf("顶层.md")).toBe("");
    expect(parentPathOf("学习/英语/")).toBe("学习/");
  });

  test.each([
    ["@", { start: 0, query: "" }],
    ["帮我复习 @英语", { start: 5, query: "英语" }],
    ["句首@英语", { start: 2, query: "英语" }],
  ])("光标处触发：%s", (text, expected) => {
    expect(detectMention(text, text.length)).toEqual(expected);
  });

  test.each([
    "邮箱 me@example.com",
    "账号 a.b+c@mail.com",
    "@英语 后面",
    "@英语，重点",
    "没有触发符",
  ])("不触发：%s", text => {
    expect(detectMention(text, text.length)).toBeNull();
  });

  test("光标在 @ 之前或文本为空时不触发", () => {
    expect(detectMention("", 0)).toBeNull();
    expect(detectMention("@英语", 0)).toBeNull();
  });

  test("模糊匹配：文件名开头 > 文件名包含 > 路径包含 > 子序列", () => {
    const candidates = buildMentionCandidates([note("学习/英语语法.md"), note("语法/英语.md"), note("其他/英语阅读.md")]);
    const label = candidates.find(item => item.path === "语法/英语.md")!;
    expect(mentionScore(label, "英语")).toBe(4);
    expect(mentionScore(candidates.find(item => item.path === "学习/英语语法.md")!, "语法")).toBe(3);
    expect(mentionScore(candidates.find(item => item.path === "其他/英语阅读.md")!, "其他")).toBe(2);
    expect(mentionScore(candidates.find(item => item.path === "其他/英语阅读.md")!, "英阅")).toBe(1);
    expect(mentionScore(candidates.find(item => item.path === "其他/英语阅读.md")!, "法语")).toBe(-1);
  });

  test("关键词为空时最近使用排最前并标注分组", () => {
    const candidates = buildMentionCandidates([note("a.md"), note("b.md"), note("c.md")]);
    const matched = matchMentionCandidates(candidates, "", ["c.md"], ["a.md"]);
    expect(matched.map(item => item.path)).toEqual(["c.md", "a.md", "b.md"]);
    expect(matched[0].recent).toBe(true);
    expect(matched[1].selected).toBe(true);
  });

  test("有关键词时按得分排序，不匹配的候选被过滤", () => {
    const candidates = buildMentionCandidates([note("英语/语法.md"), note("数学/函数.md")]);
    expect(matchMentionCandidates(candidates, "英语").map(item => item.path)).toEqual(["英语/", "英语/语法.md"]);
    expect(matchMentionCandidates(candidates, "不存在的资料")).toEqual([]);
  });

  test("候选数量受上限约束", () => {
    const candidates = buildMentionCandidates(Array.from({ length: 30 }, (_, index) => note(`目录${index}/笔记${index}.md`)));
    expect(matchMentionCandidates(candidates, "")).toHaveLength(12);
  });

  test("选中只移除当前 @关键词 并返回光标位置", () => {
    expect(applyMention("帮我复习 @英语，重点看错题", { start: 5, query: "英语" })).toEqual({ text: "帮我复习 ，重点看错题", caret: 5 });
    expect(applyMention("学习 @", { start: 3, query: "" })).toEqual({ text: "学习 ", caret: 3 });
  });

  test("范围与文本不一致的过期候选不回写", () => {
    expect(applyMention("帮我复习 @英语", { start: 2, query: "英语" })).toBeNull();
  });

  test("多选去重与单项移除", () => {
    expect(nextSelectedPaths(["a.md"], "b.md")).toEqual(["a.md", "b.md"]);
    expect(nextSelectedPaths(["a.md"], "a.md")).toBeNull();
    expect(removedSelectedPaths(["a.md", "b.md"], "a.md")).toEqual(["b.md"]);
    expect(removedSelectedPaths(["a.md"], "b.md")).toBeNull();
  });

  test("最近使用去重、置顶并截断", () => {
    expect(pushRecentPath(["a.md", "b.md"], "b.md")).toEqual(["b.md", "a.md"]);
    expect(pushRecentPath(["a.md"], "c.md", 2)).toEqual(["c.md", "a.md"]);
  });

  test("类型判定对扩展名大小写不敏感", () => {
    expect(mentionKindOf("A.QWORD")).toBe("wordGroup");
    expect(mentionKindOf("A.QDECK")).toBe("cardDeck");
    expect(mentionKindOf("A.MD")).toBe("note");
    expect(mentionKindOf("目录/")).toBe("folder");
  });
});
