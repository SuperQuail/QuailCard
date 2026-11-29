import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { markdownBlocksExtension } from "./markdownBlocks";

describe("markdownBlocksExtension", () => {
  it("为标题行、引用行与嵌套引用挂上对应的块级行装饰", () => {
    const doc = "# 一级标题\n\n> 一层引用\n>> 二层引用\n\n- 这是一个很长的列表项\n\n%% 隐藏草稿 %%";
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc,
        extensions: [markdown({ base: markdownLanguage }), markdownBlocksExtension()],
      }),
    });
    try {
      expect(view.dom.querySelector(".qc-md-heading-line-1")).not.toBeNull();
      expect(view.dom.querySelector(".qc-md-quote-depth-1")).not.toBeNull();
      expect(view.dom.querySelector(".qc-md-quote-depth-2")).not.toBeNull();
      expect(view.dom.querySelector(".qc-list-hang-line")).not.toBeNull();
      // 光标在 0 时单行 %% 注释被隐藏。
      expect(view.dom.textContent).not.toContain("隐藏草稿");
    } finally {
      view.destroy();
    }
  });
});
