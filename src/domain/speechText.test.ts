import { describe, expect, it } from "vitest";
import { prepareSpeechText, splitSpeechChunks } from "./speechText";

describe("speechText", () => {
  it("清洗 frontmatter、双链别名、锚点、图片、高亮与注释", () => {
    const raw = [
      "---",
      "tags: [rust]",
      "---",
      "## 核心概念",
      "> 这是 ==关键内容==，参考 [[所有权机制|所有权]] 与 [官方文档](https://doc.rust-lang.org)。^qc-abc123",
      "![示意图](attachments/demo.png)",
      "<!-- 内部备注 -->",
      "%% 隐藏笔记 %%",
      "- [x] 完成练习",
    ].join("\n");

    const cleaned = prepareSpeechText(raw);
    expect(cleaned).not.toContain("tags:");
    expect(cleaned).not.toContain("^qc-abc123");
    expect(cleaned).not.toContain("attachments/demo.png");
    expect(cleaned).not.toContain("内部备注");
    expect(cleaned).not.toContain("隐藏笔记");
    expect(cleaned).toContain("核心概念");
    expect(cleaned).toContain("这是 关键内容，参考 所有权 与 官方文档。");
    expect(cleaned).toContain("完成练习");
  });

  it("按句末标点分段且不超过单段上限，并在超总长时标记截断", () => {
    const text = "第一句话很清晰。第二句话继续说明。第三句话作为结尾！";
    const result = splitSpeechChunks(text, 12, 100);
    expect(result.truncated).toBe(false);
    expect(result.chunks.length).toBeGreaterThanOrEqual(2);
    for (const chunk of result.chunks) {
      expect(Array.from(chunk).length).toBeLessThanOrEqual(12);
    }

    const capped = splitSpeechChunks("长句测试。".repeat(20), 20, 30);
    expect(capped.truncated).toBe(true);
    expect(capped.chunks.join("").length).toBeLessThanOrEqual(32);
  });
});
