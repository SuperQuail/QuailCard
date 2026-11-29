import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { isExternalHref, markdownExternalLinks } from "./markdownLinks";
import { readingMode } from "./readingMode";

describe("markdownExternalLinks", () => {
  it("仅识别标准 http/https/mailto 链接", () => {
    expect(isExternalHref("https://example.com")).toBe(true);
    expect(isExternalHref("mailto:a@b.com")).toBe(true);
    expect(isExternalHref("javascript:alert(1)")).toBe(false);
    expect(isExternalHref("./local.md")).toBe(false);
  });

  it("阅读态下给外链挂上可点击样式与悬停提示", () => {
    const onOpen = vi.fn();
    const view = new EditorView({
      parent: document.body,
      state: EditorState.create({
        doc: "参考 [官网](https://example.com/docs)",
        extensions: [
          markdown({ base: markdownLanguage }),
          readingMode.of(true),
          markdownExternalLinks(onOpen),
        ],
      }),
    });
    try {
      const link = view.dom.querySelector(".qc-ext-link") as HTMLElement | null;
      expect(link).not.toBeNull();
      expect(link?.classList.contains("is-reading")).toBe(true);
      expect(link?.getAttribute("title")).toBe("点击打开：https://example.com/docs");
    } finally {
      view.destroy();
    }
  });
});
