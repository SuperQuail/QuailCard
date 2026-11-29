import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { collectInlineTags, inlineTagsExtension } from "./inlineTags";
import { readingMode } from "./readingMode";

describe("inlineTags", () => {
  it("识别正文中的中英文与层级标签，跳过代码与十六进制色值", () => {
    const doc = "# 标题\n\n复习 #计算机/Rust 与 #重点，跳过 `#代码标签` 与颜色 #1e1e1e";
    const state = EditorState.create({
      doc,
      extensions: [markdown({ base: markdownLanguage })],
    });
    const tags = collectInlineTags(state).map((item) => item.tag);
    expect(tags).toEqual(["计算机/Rust", "重点"]);
  });

  it("阅读态点击行内标签回调标签名", () => {
    const onTagClick = vi.fn();
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc: "要点 #算法/动态规划",
        extensions: [
          markdown({ base: markdownLanguage }),
          readingMode.of(true),
          inlineTagsExtension(onTagClick),
        ],
      }),
    });
    try {
      const pill = view.dom.querySelector(".qc-inline-tag") as HTMLElement;
      expect(pill.textContent).toBe("#算法/动态规划");
      pill.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
      expect(onTagClick).toHaveBeenCalledWith("算法/动态规划");
    } finally {
      view.destroy();
    }
  });
});
