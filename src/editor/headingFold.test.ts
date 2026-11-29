import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { headingFoldExtension, headingFoldRange } from "./headingFold";

describe("headingFoldExtension", () => {
  it("按标题层级计算折叠区间并支持点击折叠与展开", () => {
    const doc = "# 第一章\n\n段落一\n\n## 小节\n内容\n\n# 第二章\n尾部";
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc,
        extensions: [markdown({ base: markdownLanguage }), headingFoldExtension()],
      }),
    });
    try {
      const range = headingFoldRange(view.state, 0);
      expect(range).not.toBeNull();
      expect(doc.slice(range!.from, range!.to)).toContain("小节");
      expect(doc.slice(range!.from, range!.to)).not.toContain("第二章");

      const firstBtn = view.dom.querySelector(".qc-heading-fold") as HTMLButtonElement;
      expect(firstBtn.getAttribute("aria-expanded")).toBe("true");
      firstBtn.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
      expect(view.dom.querySelector(".qc-heading-fold.is-folded")).not.toBeNull();
    } finally {
      view.destroy();
    }
  });
});
