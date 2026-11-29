import { describe, expect, it } from "vitest";
import { htmlToMarkdown } from "./htmlToMarkdown";

describe("htmlToMarkdown", () => {
  it("将网页标题、粗斜体、链接、列表与表格清洗为干净的 Markdown", () => {
    const html = `
      <h2>核心概念</h2>
      <p>这是 <strong>加粗</strong> 与 <mark>重点</mark>，参考 <a href="https://example.com">文档</a>。</p>
      <ul><li>第一条</li><li>第二条</li></ul>
      <table><tr><th>名</th><th>值</th></tr><tr><td>A</td><td>1</td></tr></table>
      <script>alert(1)</script>
    `;
    const md = htmlToMarkdown(html);
    expect(md).toContain("## 核心概念");
    expect(md).toContain("**加粗**");
    expect(md).toContain("==重点==");
    expect(md).toContain("[文档](https://example.com)");
    expect(md).toContain("- 第一条\n- 第二条");
    expect(md).toContain("| 名 | 值 |\n| --- | --- |\n| A | 1 |");
    expect(md).not.toContain("alert(1)");
  });

  it("纯文本 HTML 片段返回 null，不干扰默认粘贴", () => {
    expect(htmlToMarkdown("<span>普通文字</span>")).toBeNull();
  });

  it("剥离危险的 javascript: 链接协议", () => {
    const md = htmlToMarkdown('<a href="javascript:alert(1)">点我</a>');
    expect(md).toBe("点我");
  });
});
