import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { collectFootnotes, markdownFootnotesExtension } from "./markdownFootnotes";

describe("markdownFootnotesExtension", () => {
  it("渲染脚注上标、附带悬停说明并支持点击跳转到定义行", () => {
    const doc = "正文引用[^1]结束\n\n[^1]: 这是脚注详细说明";
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc,
        extensions: [markdown({ base: markdownLanguage }), markdownFootnotesExtension()],
      }),
    });
    try {
      const index = collectFootnotes(view.state);
      expect(index.references).toHaveLength(1);
      expect(index.definitions.get("1")?.text).toBe("这是脚注详细说明");

      const sup = view.dom.querySelector(".qc-footnote-ref.is-resolved") as HTMLElement;
      expect(sup.textContent).toBe("[1]");
      expect(sup.title).toContain("这是脚注详细说明");

      sup.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
      expect(view.state.selection.main.head).toBe(doc.indexOf("[^1]:"));
    } finally {
      view.destroy();
    }
  });
});
