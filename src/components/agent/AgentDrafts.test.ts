import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import AgentDrafts from "./AgentDrafts.vue";

/** 只传入模拟的会话草稿，采纳事件不连接真实存储。 */
function renderDrafts(withNew: boolean) {
  const draft = { draftId: "compare", kind: "qa", fields: { front: "问题", back: "新答案" } };
  const data = {
    path: "材料.md", adoptedIds: ["done"],
    cards: withNew ? [
      { draftId: "done", kind: "vocabulary", fields: { front: "词", back: "word" } },
      { draftId: "new", kind: "cloze", fields: { front: "{{c1::考点}}", source: "原文" } },
    ] : [],
    preview: {
      request: { mode: "regenerate", startLine: 3, endLine: 7, targetCount: 3 }, retained: 1,
      comparisons: [{ draft, changes: [{ field: "back", before: "旧答案", after: "新答案" }] }],
    },
  };
  return mount(AgentDrafts, {
    props: { disabled: false, active: true, message: { id: "msg", role: "assistant", kind: "drafts", content: "", data },
      selection: { action: "adopt", messageId: "msg", path: data.path, available: withNew ? ["new"] : [], selected: withNew ? ["new"] : [] } },
    global: { stubs: { VirtualScrollbar: true, PhoneticAudio: true } },
  });
}

describe("生成差异预览", () => {
  test("显示真实新旧字段，只提交用户勾选且未处理的新增 ID", async () => {
    const wrapper = renderDrafts(true);
    for (const text of ["旧答案", "新答案", "填空", "单词", "原文第 3–7 行", "目标 3 张"]) {
      expect(wrapper.text()).toContain(text);
    }
    expect(wrapper.findAll("input")).toHaveLength(2);
    const checkbox = wrapper.get('input[value="new"]');
    expect(wrapper.get('input[value="done"]').attributes("disabled")).toBeDefined();
    await checkbox.setValue(false);
    expect(wrapper.emitted("choose")).toEqual([["msg", []]]);
    await wrapper.setProps({ selection: { ...wrapper.props("selection")!, selected: [] } });
    await checkbox.setValue(true);
    expect(wrapper.emitted("choose")?.[1]).toEqual(["msg", ["new"]]);
    expect(wrapper.emitted("adopt")).toBeUndefined();
    wrapper.unmount();
  });

  test("纯对照不显示采纳或材料不足提示", () => {
    const wrapper = renderDrafts(false);
    expect(wrapper.find("button").exists()).toBe(false);
    expect(wrapper.text()).not.toContain("材料中没有");
    wrapper.unmount();
  });
});
