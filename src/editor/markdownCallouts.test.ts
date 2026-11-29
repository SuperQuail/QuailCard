import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { markdownExtensions } from "../markdown/parser";
import { collectCallouts, markdownCalloutExtension } from "./markdownCallouts";

describe("markdownCalloutExtension", () => {
  it("解析可折叠 Callout 卡片，点击标题切换展开收起", () => {
    const doc = "前文\n\n> [!answer]- 点击查看解析\n> 核心思路是 ==空间换时间==。";
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc,
        extensions: [
          markdown({ base: markdownLanguage, extensions: [...markdownExtensions] }),
          markdownCalloutExtension(),
        ],
      }),
    });
    try {
      const blocks = collectCallouts(view.state);
      expect(blocks).toHaveLength(1);
      expect(blocks[0]).toMatchObject({ kind: "answer", fold: "-", title: "点击查看解析" });

      const body = view.dom.querySelector(".qc-callout-body") as HTMLElement;
      expect(body).not.toBeNull();
      expect(body.hidden).toBe(true);

      (view.dom.querySelector(".qc-callout-toggle") as HTMLButtonElement).click();
      expect(body.hidden).toBe(false);
      expect(body.querySelector("mark.qc-md-highlight")?.textContent).toBe("空间换时间");
    } finally {
      view.destroy();
    }
  });
});
