import { describe, expect, test } from "vitest";
import {
  clampPanelPosition,
  clampSelectionBarPosition,
  classifySelection,
  composeAskDraft,
  extractExampleSentence,
  selectionActions,
} from "./textSelection";

describe("划词选区分类", () => {
  test("英文单词、短语、句子、段落与中文各自归类", () => {
    expect(classifySelection(" ephemeral. ")).toBe("word");
    expect(classifySelection("take off")).toBe("phrase");
    expect(classifySelection("Fame is often ephemeral.")).toBe("sentence");
    expect(classifySelection("第一段。\n第二段。")).toBe("paragraph");
    expect(classifySelection("现在完成时")).toBe("chinese");
    expect(classifySelection("   ")).toBeNull();
  });

  test("超过四个词的英文按句子处理，不送去查词", () => {
    expect(classifySelection("have finished my homework already")).toBe("sentence");
  });

  test("操作集合与计划表格一致", () => {
    expect(selectionActions("word")).toMatchObject({ lookup: true, speak: true, collect: true, translate: false });
    expect(selectionActions("phrase")).toMatchObject({ lookup: true, translate: true, collect: false });
    expect(classifySelection("take\noff")).toBe("paragraph");
    for (const text of ["中文", "中文 and English", "A long sentence. ".repeat(40), "one\ntwo", "Hello world!"]) {
      expect(selectionActions(classifySelection(text)!)).toMatchObject({
        lookup: false, speak: true, translate: true, explain: true, followUp: true, copy: true,
      });
    }
  });
});

describe("原句提取", () => {
  const text = "Fame is often ephemeral. It fades quickly.";

  test("向前后扩展到最近的句末边界", () => {
    expect(extractExampleSentence(text, "ephemeral")).toBe("Fame is often ephemeral.");
  });

  test("选区不在正文中或原句并不更长时返回空串", () => {
    expect(extractExampleSentence(text, "missing")).toBe("");
    expect(extractExampleSentence("ephemeral", "ephemeral")).toBe("");
  });

  test("换行同样作为边界，空白被压缩", () => {
    expect(extractExampleSentence("标题\n  Fame   is ephemeral.  \n下一句", "ephemeral")).toBe("Fame is ephemeral.");
  });
});

describe("浮条与浮窗定位", () => {
  const viewport = { width: 1000, height: 800 };

  test("默认放在选区上方并水平居中", () => {
    expect(clampSelectionBarPosition({ left: 400, right: 500, top: 300, bottom: 320 }, viewport))
      .toEqual({ x: 450, y: 288, below: false });
  });

  test("靠近左右边缘时夹在视口内", () => {
    expect(clampSelectionBarPosition({ left: 0, right: 40, top: 300, bottom: 320 }, viewport).x).toBe(128);
    expect(clampSelectionBarPosition({ left: 960, right: 1000, top: 300, bottom: 320 }, viewport).x).toBe(872);
  });

  test("上方空间不足时改放到选区下方", () => {
    expect(clampSelectionBarPosition({ left: 400, right: 500, top: 20, bottom: 40 }, viewport))
      .toEqual({ x: 450, y: 52, below: true });
  });

  test("浮窗优先放在锚点下方，下方不足时翻到上方且不越界", () => {
    expect(clampPanelPosition({ x: 500, y: 100 }, viewport, { width: 360, height: 220 }))
      .toEqual({ left: 320, top: 112 });
    expect(clampPanelPosition({ x: 990, y: 700 }, viewport, { width: 360, height: 220 }))
      .toEqual({ left: 628, top: 468 });
  });
});

describe("追问草稿", () => {
  test("解释与追问措辞不同，且压缩空白", () => {
    expect(composeAskDraft("explain", "  Fame   is ephemeral. ")).toBe("请解释这段内容：\n「Fame is ephemeral.」");
    expect(composeAskDraft("followUp", "现在完成时")).toContain("我的问题是：");
  });

  test("超长选区被截断，避免草稿被整段正文占满", () => {
    expect(composeAskDraft("explain", "a".repeat(900), 10)).toContain("「aaaaaaaaaa」");
  });
});
