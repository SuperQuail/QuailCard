import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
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

/** Agent 面板桩：带一个打开工具配置的按钮，用于验证从 Agent 进入独立配置子页。 */
const agentStub = {
  emits: ["open-tool"],
  template: `<div data-testid="agent-stub"><button type="button" data-testid="open-bilibili-tool" @click="$emit('open-tool', 'bilibili')">配置</button></div>`,
};

/** 视频转笔记配置桩：配置页内容由真实组件承担，这里只验证页面切换。 */
const bilibiliStub = { template: `<div data-testid="bilibili-stub"></div>` };

/** 各设置面板一律桩化：它们各自的表单、后端调用与滚动条逻辑不在覆盖层测试范围内。 */
const stubs = {
  AppearanceSettings: true,
  LibrarySettings: true,
  StudySettings: true,
  ModelSettings: true,
  AgentSettings: agentStub,
  BilibiliToolSettings: bilibiliStub,
  VirtualScrollbar: true,
};

/** jsdom 未实现 scrollIntoView；先装占位方法，避免可选链命中真实锚点时抛「不是函数」。 */
beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

/** jsdom 的 innerWidth 可写；按窄屏断点（<768）切换后各用例互不影响。 */
const desktopInnerWidth = window.innerWidth;
afterEach(() => {
  window.innerWidth = desktopInnerWidth;
});

/** 按默认 props 挂载覆盖层；initialSection 模拟外部入口（底栏 MCP 状态、视频入口等）。 */
function mountOverlay(initialSection: "mcp" | "tools" | "tools:bilibili" | null = null) {
  return mount(SettingsOverlay, { props: { ...baseProps, initialSection }, global: { stubs } });
}

/** 按文案取左侧类别按钮。 */
function tabButton(wrapper: ReturnType<typeof mountOverlay>, label: string) {
  return wrapper.findAll("nav button").find((button) => button.get(".tab-label").text() === label)!;
}

describe("设置覆盖层分类导航", () => {
  test("一级分类为外观、Agent、笔记库、模型、学习，工具入口归 Agent", async () => {
    const wrapper = mountOverlay();
    expect(wrapper.findAll("nav button .tab-label").map((label) => label.text())).toEqual([
      "外观",
      "Agent",
      "笔记库",
      "模型",
      "学习",
    ]);
    expect(tabButton(wrapper, "外观").classes()).toContain("text-accent-strong");

    const agentTab = wrapper.get('[data-testid="agent-main"]').element.parentElement as HTMLElement;
    expect(agentTab.style.display).toBe("none");

    await tabButton(wrapper, "Agent").trigger("click");
    await nextTick();
    expect(agentTab.style.display).toBe("");
    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-stub"]').isVisible()).toBe(true);
    expect(wrapper.find('[data-testid="tool-detail-page"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("Agent 中打开工具配置后只显示独立配置页，可返回 Agent", async () => {
    const wrapper = mountOverlay();
    await tabButton(wrapper, "Agent").trigger("click");
    await nextTick();
    await wrapper.get('[data-testid="open-bilibili-tool"]').trigger("click");
    await nextTick();

    expect(wrapper.get('[data-testid="tool-detail-page"]').isVisible()).toBe(true);
    expect((wrapper.get('[data-testid="agent-main"]').element as HTMLElement).style.display).toBe("none");
    expect(wrapper.get('[data-testid="bilibili-stub"]').isVisible()).toBe(true);
    expect(wrapper.get('[aria-label="返回 Agent"]').isVisible()).toBe(true);

    await wrapper.get('[aria-label="返回 Agent"]').trigger("click");
    await nextTick();
    expect(wrapper.find('[data-testid="tool-detail-page"]').exists()).toBe(false);
    expect((wrapper.get('[data-testid="agent-main"]').element as HTMLElement).style.display).toBe("");
    wrapper.unmount();
  });

  test("initialSection 为 tools:bilibili 时切到 Agent 并直接显示独立配置页", async () => {
    const wrapper = mountOverlay("tools:bilibili");
    await nextTick();

    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-main"]').isVisible()).toBe(false);
    expect(wrapper.get('[data-testid="bilibili-stub"]').isVisible()).toBe(true);
    expect(wrapper.get('[aria-label="返回 Agent"]').isVisible()).toBe(true);
    wrapper.unmount();
  });

  test("initialSection 为 tools 时切到 Agent 的工具入口列表", async () => {
    const wrapper = mountOverlay("tools");
    await nextTick();

    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-main"]').isVisible()).toBe(true);
    expect(wrapper.find('[data-testid="tool-detail-page"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("initialSection 为 mcp 时切到 Agent 页，工具入口保持列表态", async () => {
    const wrapper = mountOverlay("mcp");
    await nextTick();

    expect(tabButton(wrapper, "Agent").classes()).toContain("text-accent-strong");
    expect(wrapper.get('[data-testid="agent-main"]').isVisible()).toBe(true);
    expect(wrapper.find('[data-testid="tool-detail-page"]').exists()).toBe(false);
    wrapper.unmount();
  });
});

describe("设置覆盖层窄屏布局", () => {
  /** 把 jsdom 视口切到手机宽度，覆盖层应在挂载时读取这个断点。 */
  function useNarrowViewport(): void {
    window.innerWidth = 390;
  }

  /** v-show 的可见性直接读 inline display：jsdom 的 computed style 可能留下旧值。 */
  function displayOf(wrapper: ReturnType<typeof mountOverlay>, selector: string): string {
    return (wrapper.get(selector).element as HTMLElement).style.display;
  }

  test("窄屏先显示分类列表，点选分类后进入详情并可返回", async () => {
    useNarrowViewport();
    const wrapper = mountOverlay();
    await nextTick();

    expect(displayOf(wrapper, "[data-testid='settings-nav']")).not.toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-content']")).toBe("none");

    await tabButton(wrapper, "学习").trigger("click");
    await nextTick();
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-content']")).not.toBe("none");
    expect(wrapper.find('[aria-label="返回设置分类"]').exists()).toBe(true);

    await wrapper.get('[aria-label="返回设置分类"]').trigger("click");
    await nextTick();
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).not.toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-content']")).toBe("none");
    wrapper.unmount();
  });

  test("窄屏由 initialSection 直达工具配置页，返回键先回 Agent 再回分类列表", async () => {
    useNarrowViewport();
    const wrapper = mountOverlay("tools:bilibili");
    await nextTick();

    expect(displayOf(wrapper, "[data-testid='settings-content']")).not.toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).toBe("none");
    expect(wrapper.get('[data-testid="bilibili-stub"]').isVisible()).toBe(true);

    const exposed = wrapper.vm as unknown as { handleSettingsBack: () => boolean };
    expect(exposed.handleSettingsBack()).toBe(true);
    await nextTick();
    expect(wrapper.find('[data-testid="tool-detail-page"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="agent-main"]').isVisible()).toBe(true);
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).toBe("none");
    expect(wrapper.find('[aria-label="返回设置分类"]').exists()).toBe(true);

    expect(exposed.handleSettingsBack()).toBe(true);
    await nextTick();
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).not.toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-content']")).toBe("none");
    expect(exposed.handleSettingsBack()).toBe(false);
    wrapper.unmount();
  });

  test("回到宽屏时恢复双栏并显示当前分类", async () => {
    useNarrowViewport();
    const wrapper = mountOverlay();
    await nextTick();
    await tabButton(wrapper, "模型").trigger("click");
    await nextTick();

    window.innerWidth = desktopInnerWidth;
    window.dispatchEvent(new Event("resize"));
    await nextTick();
    expect(displayOf(wrapper, "[data-testid='settings-nav']")).not.toBe("none");
    expect(displayOf(wrapper, "[data-testid='settings-content']")).not.toBe("none");
    expect(tabButton(wrapper, "模型").classes()).toContain("text-accent-strong");
    wrapper.unmount();
  });
});
