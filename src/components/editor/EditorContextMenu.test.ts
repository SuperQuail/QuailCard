import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import EditorContextMenu from "./EditorContextMenu.vue";

describe("EditorContextMenu", () => {
  it("选中文本时展示 DeepSeek 朗读、复制与格式化动作", async () => {
    const wrapper = mount(EditorContextMenu, {
      props: {
        request: {
          x: 120,
          y: 160,
          hasSelection: true,
          lookupWord: "ephemeral",
          readOnly: false,
          reading: false,
          speaking: false,
        },
      },
      global: { stubs: { Teleport: true } },
    });

    const labels = wrapper.findAll('[role="menuitem"]').map((item) => item.text());
    expect(labels.some((text) => text.includes("朗读选中文本"))).toBe(true);
    expect(labels.some((text) => text.includes("拆成卡片"))).toBe(true);
    expect(labels.some((text) => text.includes("查询词典"))).toBe(true);
    expect(labels.some((text) => text.includes("荧光高亮"))).toBe(true);

    await wrapper.findAll('[role="menuitem"]')[0]!.trigger("click");
    expect(wrapper.emitted("speak")).toHaveLength(1);
    wrapper.unmount();
  });

  it("阅读态下隐藏写操作，仍保留朗读选中文本与复制", () => {
    const wrapper = mount(EditorContextMenu, {
      props: {
        request: {
          x: 100,
          y: 100,
          hasSelection: true,
          lookupWord: null,
          readOnly: true,
          reading: true,
          speaking: true,
        },
      },
      global: { stubs: { Teleport: true } },
    });

    const labels = wrapper.findAll('[role="menuitem"]').map((item) => item.text());
    expect(labels.some((text) => text.includes("朗读选中文本"))).toBe(true);
    expect(labels.some((text) => text.includes("停止朗读"))).toBe(true);
    expect(labels.some((text) => text.includes("复制"))).toBe(true);
    expect(labels.some((text) => text.includes("剪切"))).toBe(false);
    expect(labels.some((text) => text.includes("插入表格"))).toBe(false);
    wrapper.unmount();
  });
});
