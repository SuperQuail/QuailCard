import { describe, expect, it } from "vitest";
import { markdownParser } from "./parser";
import { HIGHLIGHT } from "./highlight";

describe("highlightExtension", () => {
  it("识别单行 ==高亮== 并生成 Highlight 节点", () => {
    const doc = "这是 ==核心考点== 内容";
    const tree = markdownParser.parse(doc);
    const found: string[] = [];
    tree.iterate({
      enter(node) {
        if (node.name === HIGHLIGHT) {
          found.push(doc.slice(node.from, node.to));
        }
      },
    });
    expect(found).toEqual(["==核心考点=="]);
  });

  it("忽略带空格的等号比较式与连续三个等号", () => {
    for (const doc of ["a == b == c", "=== 标题 ===", "==未闭合"]) {
      const tree = markdownParser.parse(doc);
      let hasHighlight = false;
      tree.iterate({
        enter(node) {
          if (node.name === HIGHLIGHT) hasHighlight = true;
        },
      });
      expect(hasHighlight).toBe(false);
    }
  });
});
