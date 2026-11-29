import { describe, expect, test } from "vitest";
import { hasClozeBlank, nextClozeGroup, parseClozeSegments, wrapSelectionAsCloze } from "./cloze";

describe("挖空卡（Cloze）纯领域解析", () => {
  test("解析标准组号、带提示与极简三种挖空写法", () => {
    const segs = parseClozeSegments("TCP 通过 {{c1::三次握手::连接建立}} 建立连接，用 {{四次挥手}} 断开。");
    expect(segs).toEqual([
      { kind: "text", text: "TCP 通过 " },
      { kind: "blank", id: "blank-0", group: 1, answer: "三次握手", hint: "连接建立" },
      { kind: "text", text: " 建立连接，用 " },
      { kind: "blank", id: "blank-1", group: 1, answer: "四次挥手", hint: "" },
      { kind: "text", text: " 断开。" },
    ]);
    expect(hasClozeBlank("普通文本")).toBe(false);
    expect(hasClozeBlank("空挖空 {{c1::  }}")).toBe(false);
  });

  test("一键包裹选中文本并自动递增 cN 编号", () => {
    const first = wrapSelectionAsCloze("volatile 保证可见性与禁止指令重排", 11, 14);
    expect(first.text).toBe("volatile 保证{{c1::可见性}}与禁止指令重排");
    expect(nextClozeGroup(first.text)).toBe(2);

    const second = wrapSelectionAsCloze(first.text, 23, 29);
    expect(second.text).toBe("volatile 保证{{c1::可见性}}与{{c2::禁止指令重排}}");
  });
});
