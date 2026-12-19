import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { beforeEach, describe, expect, test, vi } from "vitest";
import SettingsOverlay from "./SettingsOverlay.vue";

/** 覆盖层必需的 props：子面板全部桩化，因此不需要真实 vault、供应商与 MCP 数据。 */
const baseProps = {
  theme: "light" as const,
  fontSize: "standard" as const,
  vaultPath: "D:/Vault",
  recentVaults: [],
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

/** 工具面板桩：把收到的 openTool 回写到 data 属性，用于验证覆盖层的透传结果。 */
const toolsStub = {
  props: ["openTool"],
  template: `<div data-testid="tools-stub" :data-open-tool="openTool ?? ''"></div>`,
};

/**
 * 各设置面板一律桩化：它们各自的表单、后端调用与滚动条逻辑不在覆盖层测试范围内。
 */
const stubs = {
  GeneralSettings: true,
  AppearanceSettings: true,
  ModelSettings: true,
  VaultSecuritySettings: true,
  VirtualScrollbar: true,
  ToolsSettings: toolsStub,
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
  test("类别按钮含工具页签，点击后显示工具面板", async () => {
    const wrapper = mountOverlay();
    expect(wrapper.findAll("nav button").map((button) => button.text())).toEqual([
      "通用",
      "外观",
      "模型",
      "工具",
      "安全",
    ]);

    const toolsTab = tabButton(wrapper, "工具");
    // 未点击前工具面板由 v-show 隐藏；jsdom 的 computed style 会缓存，这里直接检查内联 display。
    const toolsPanel = wrapper.get('[data-testid="tools-stub"]').element.parentElement as HTMLElement;
    expect(toolsPanel.style.display).toBe("none");

    await toolsTab.trigger("click");
    await nextTick();
    expect(toolsPanel.style.display).toBe("");
    expect(toolsTab.classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="tools-stub"]').isVisible()).toBe(true);
    // 未指定 initialSection 时停留在工具列表，不要求直达某个工具。
    expect(wrapper.get('[data-testid="tools-stub"]').attributes("data-open-tool")).toBe("");
    wrapper.unmount();
  });

  test("initialSection 为 tools:bilibili 时切到工具页并透传 openTool", async () => {
    const wrapper = mountOverlay("tools:bilibili");
    await nextTick();

    expect(tabButton(wrapper, "工具").classes()).toContain("text-accent-strong");
    const stub = wrapper.get('[data-testid="tools-stub"]');
    expect(stub.isVisible()).toBe(true);
    expect(stub.attributes("data-open-tool")).toBe("bilibili");
    wrapper.unmount();
  });

  test("initialSection 为 mcp 时仍切到通用页，工具面板保持隐藏", async () => {
    const wrapper = mountOverlay("mcp");
    await nextTick();

    expect(tabButton(wrapper, "通用").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="tools-stub"]').isVisible()).toBe(false);
    expect(wrapper.get('[data-testid="tools-stub"]').attributes("data-open-tool")).toBe("");
    wrapper.unmount();
  });
});
