import { CompletionContext } from "@codemirror/autocomplete";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { slashCompletionSource } from "./slashMenu";

describe("slashCompletionSource", () => {
  it("行首输入 / 弹出块插入候选项，行中路径不误触发", async () => {
    const source = slashCompletionSource();

    const state1 = EditorState.create({ doc: "/tab", extensions: [markdown({ base: markdownLanguage })] });
    const res1 = await source(new CompletionContext(state1, 4, false));
    expect(res1).not.toBeNull();
    expect(res1!.options.some((item) => item.label === "/table")).toBe(true);

    const state2 = EditorState.create({ doc: "参考 a/b", extensions: [markdown({ base: markdownLanguage })] });
    const res2 = await source(new CompletionContext(state2, 6, false));
    expect(res2).toBeNull();
  });
});
