import { describe, expect, test } from "vitest";
import { markdownToPlainText, messageQuoteExcerpt } from "./plainText";

describe("markdownToPlainText", () => {
  test("移除标题、强调、删除线、行内代码、链接与双链语法但保留正文", () => {
    const md = [
      "## 核心结论",
      "",
      "先看 **重点**、*斜体*、~~旧写法~~、`code`、==高亮==，见 [文档](https://example.com) 和 [[数学/线代|线性代数]]。",
    ].join("\n");
    expect(markdownToPlainText(md)).toBe(
      "核心结论\n\n先看 重点、斜体、旧写法、code、高亮，见 文档 和 线性代数。",
    );
  });

  test("保留列表缩进、代码块正文、表格制表符与公式内容", () => {
    const md = [
      "- 第一项",
      "  - 子项",
      "",
      "```ts",
      "const x = 1;",
      "```",
      "",
      "| 列A | 列B |",
      "| --- | --- |",
      "| 1 | 2 |",
      "",
      "行内公式 $a^2+b^2=c^2$。",
    ].join("\n");
    const plain = markdownToPlainText(md);
    expect(plain).toContain("• 第一项\n  ◦ 子项");
    expect(plain).toContain("const x = 1;");
    expect(plain).not.toContain("```");
    expect(plain).toContain("列A\t列B\n1\t2");
    expect(plain).toContain("行内公式 a^2+b^2=c^2。");
  });

  test("messageQuoteExcerpt 压缩空白并按码点截断", () => {
    expect(messageQuoteExcerpt("### 标题\n\n第一行\n第二行", 10)).toBe("标题 第一行 第二行");
    expect(messageQuoteExcerpt("😀".repeat(12), 5)).toBe(`${"😀".repeat(5)}…`);
  });
});
