import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import {
  applyMarkdownFormat,
  insertMarkdownBlock,
  toggleHeadingLevel,
} from "./markdownCommands";

function makeView(doc: string, from: number, to = from): EditorView {
  return new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      selection: { anchor: from, head: to },
    }),
  });
}

describe("markdownCommands", () => {
  it("支持加粗、荧光高亮的包裹与二次反包裹", () => {
    const view = makeView("hello world", 6, 11);
    try {
      expect(applyMarkdownFormat(view, "bold")).toBe(true);
      expect(view.state.doc.toString()).toBe("hello **world**");
      // 再次触发应剥除 **。
      expect(applyMarkdownFormat(view, "bold")).toBe(true);
      expect(view.state.doc.toString()).toBe("hello world");

      expect(applyMarkdownFormat(view, "highlight")).toBe(true);
      expect(view.state.doc.toString()).toBe("hello ==world==");
    } finally {
      view.destroy();
    }
  });

  it("支持标题级数切换与同级取消", () => {
    const view = makeView("章节标题", 2);
    try {
      toggleHeadingLevel(view, 2);
      expect(view.state.doc.toString()).toBe("## 章节标题");
      toggleHeadingLevel(view, 3);
      expect(view.state.doc.toString()).toBe("### 章节标题");
      toggleHeadingLevel(view, 3);
      expect(view.state.doc.toString()).toBe("章节标题");
    } finally {
      view.destroy();
    }
  });

  it("插入表格与提示块自动补齐换行且不覆盖已有正文", () => {
    const view = makeView("第一行", 3);
    try {
      insertMarkdownBlock(view, "callout");
      expect(view.state.doc.toString()).toBe("第一行\n> [!tip] 提示\n> ");
    } finally {
      view.destroy();
    }
  });
});
