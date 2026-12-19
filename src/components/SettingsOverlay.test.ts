import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { beforeEach, describe, expect, test, vi } from "vitest";
import SettingsOverlay from "./SettingsOverlay.vue";

/** 覆盖层必需的 props：子面板全部桩化，因此不需要真实 vault、供应商与 MCP 数据。 */
const baseProps = {
  theme: "light" as const,
  fontSize: "standard" as const,
  vaultPath: "D:/Vault",
  providers: [],
  activeProviderId: "",
  vaultStatus: null,
  aiGradingEnabled: false,
  permanentDelete: false,
  updateLinksOnRename: true,
  attachmentFolder: "attachments",
  attachmentFolderSaving: false,
  attachmentFolderStatus: "",
  dataLocations: { cardsDir: null, configDir: "C:/Users/demo/AppData/Roaming/QuailCard" },
};

/** Agent 面板桩：把收到的 openTool 回写到 data 属性，用于验证覆盖层的透传结果。 */
const agentStub = {
  props: ["openTool"],
  template: `<div data-testid="agent-stub" :data-open-tool="openTool ?? ''"></div>`,
};

/** 各设置面板一律桩化：它们各自的表单、后端调用与滚动条逻辑不在覆盖层测试范围内。 */
const stubs = {
  AppearanceSettings: true,
  LibrarySettings: true,
  StudySettings: true,
  ModelSettings: true,
  AgentSettings: agentStub,
  VirtualScrollbar: true,
};

/** jsdom 未实现 scrollIntoView；先装占位方法，避免可选链命中真实锚点时抛「不是函数」。 */
beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

/** 按默认 props 挂载覆盖层；initialSection 模拟外部入口（底栏 MCP 状态、视频入口等）。 */
function mountOverlay(initialSection: "mcp" | "tools" | "tools:bilibili" | null = null) {
  return mount(SettingsOverlay, { props: { ...baseProps, initialSection }, global: { stubs } });
}

/** 按文案取左侧类别按钮。 */
function tabButton(wrapper: ReturnType<typeof mountOverlay>, label: string) {
  return wrapper.findAll("nav button").find((button) => button.text().includes(label))!;
}

describe("设置覆盖层分类导航", () => {
  test("一级分类为外观、Agent、笔记库、模型、学习，默认展示外观", async () => {
    const wrapper = mountOverlay();
    expect(wrapper.findAll("nav button").map((button) => button.text())).toEqual([
      "外观",
      "Agent",
      "笔记库",
      "模型",
      "学习",
    ]);
    expect(tabButton(wrapper, "外观").classes()).toContain("text-accent-strong");

    const agentPanel = wrapper.get('[data-testid="agent-stub"]').element.parentElement as HTMLElement;
    expect(agentPanel.style.display).toBe("none");

    await tabButton(wrapper, "Agent").trigger("click");
    await nextTick();
    expect(agentPanel.style.display).toBe("");
    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-stub"]').isVisible()).toBe(true);
    expect(wrapper.get('[data-testid="agent-stub"]').attributes("data-open-tool")).toBe("");
    wrapper.unmount();
  });

  test("initialSection 为 tools:bilibili 时切到 Agent 页并透传 openTool", async () => {
    const wrapper = mountOverlay("tools:bilibili");
    await nextTick();

    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    const stub = wrapper.get('[data-testid="agent-stub"]');
    expect(stub.isVisible()).toBe(true);
    expect(stub.attributes("data-open-tool")).toBe("bilibili");
    wrapper.unmount();
  });

  test("initialSection 为 mcp 时切到 Agent 页，工具入口保持列表态", async () => {
    const wrapper = mountOverlay("mcp");
    await nextTick();

    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-stub"]').isVisible()).toBe(true);
    expect(wrapper.get('[data-testid="agent-stub"]').attributes("data-open-tool")).toBe("");
    wrapper.unmount();
  });
});
