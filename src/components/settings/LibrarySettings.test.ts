import { mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { setPlatform } from "../../services/platform";
import LibrarySettings from "./LibrarySettings.vue";

/** 笔记库设置的必需 props：测试只关心分组与文件行为开关。 */
const baseProps = {
  vaultPath: "D:/Vault",
  vaultStatus: null,
  permanentDelete: false,
  updateLinksOnRename: true,
  attachmentFolder: "attachments",
  attachmentFolderSaving: false,
  attachmentFolderStatus: "",
  dataLocations: { cardsDir: null, configDir: "C:/Users/demo/AppData/Roaming/QuailCard" },
};

describe("笔记库设置", () => {
  beforeEach(() => setPlatform("desktop"));
  afterEach(() => setPlatform("desktop"));

  test("按 Vault、文件行为、存储位置、安全分组", () => {
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.get("h2").text()).toBe("笔记库");
    expect(wrapper.findAll(".setting-section-title").map((title) => title.text())).toEqual([
      "Vault",
      "文件行为",
      "存储位置",
      "安全",
    ]);
    expect(wrapper.text()).toContain("密码保护");
    expect(wrapper.text()).not.toContain("复习");
    expect(wrapper.text()).not.toContain("语音模拟面试");
    wrapper.unmount();
  });

  test("展示永久删除开关", () => {
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.text()).toContain("永久删除");
    const toggle = wrapper.get('[aria-label="开启永久删除"]');
    expect(toggle.attributes("role")).toBe("switch");
    expect(toggle.attributes("aria-checked")).toBe("false");
    wrapper.unmount();
  });

  test("点击开关上抛开启事件", async () => {
    const wrapper = mount(LibrarySettings, { props: baseProps });
    await wrapper.get('[aria-label="开启永久删除"]').trigger("click");
    expect(wrapper.emitted("update-permanent-delete")).toEqual([[true]]);
    wrapper.unmount();
  });

  test("已开启时开关高亮，点击上抛关闭事件", async () => {
    const wrapper = mount(LibrarySettings, { props: { ...baseProps, permanentDelete: true } });
    const toggle = wrapper.get('[aria-label="关闭永久删除"]');
    expect(toggle.attributes("aria-checked")).toBe("true");
    expect(toggle.classes()).toContain("is-on");
    await toggle.trigger("click");
    expect(wrapper.emitted("update-permanent-delete")).toEqual([[false]]);
    wrapper.unmount();
  });

  test("Android 上永久删除开关禁用并说明，点击不上抛事件", async () => {
    setPlatform("android");
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.text()).toContain("Android 没有系统回收站，删除将始终为永久删除，无法恢复。");
    const toggle = wrapper.get('[aria-label="Android 没有系统回收站，删除一律永久生效"]');
    expect(toggle.attributes("disabled")).toBeDefined();
    expect(toggle.attributes("aria-checked")).toBe("true");
    expect(toggle.classes()).toContain("is-on");
    await toggle.trigger("click");
    expect(wrapper.emitted("update-permanent-delete")).toBeUndefined();
    wrapper.unmount();
  });

  test("改名联动开关默认开启，点击上抛关闭事件", async () => {
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.text()).toContain("改名时更新引用链接");
    const toggle = wrapper.get('[aria-label="关闭改名时更新引用链接"]');
    expect(toggle.attributes("role")).toBe("switch");
    expect(toggle.attributes("aria-checked")).toBe("true");
    await toggle.trigger("click");
    expect(wrapper.emitted("update-links-on-rename")).toEqual([[false]]);
    wrapper.unmount();
  });

  test("不再展示最近打开列表，也不再渲染 MCP 小节", () => {
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.text()).not.toContain("最近打开");
    expect(wrapper.text()).not.toContain("MCP");
    expect(wrapper.find("#mcp-settings-section").exists()).toBe(false);
    wrapper.unmount();
  });

  test("Android 显示备份与迁移入口并上抛导入/导出事件", async () => {
    setPlatform("android");
    const wrapper = mount(LibrarySettings, { props: baseProps });
    expect(wrapper.text()).toContain("备份与迁移");
    expect(wrapper.text()).toContain("不包含 API Key");
    await wrapper.findAll("button").find((button) => button.text().includes("导入 ZIP"))!.trigger("click");
    await wrapper.findAll("button").find((button) => button.text().includes("导出 ZIP"))!.trigger("click");
    expect(wrapper.emitted("import-vault-archive")).toEqual([[]]);
    expect(wrapper.emitted("export-vault-archive")).toEqual([[]]);
    wrapper.unmount();
  });

  test("Android 隐藏更换 Vault 与数据目录定位按钮，不展示桌面路径", () => {
    setPlatform("android");
    const wrapper = mount(LibrarySettings, {
      props: {
        ...baseProps,
        vaultPath: "/data/user/0/io.github.superquail.quailcard/vault",
        dataLocations: { cardsDir: "/data/user/0/io.github.superquail.quailcard/vault/.quailcard", configDir: "/data/user/0/io.github.superquail.quailcard" },
      },
    });
    expect(wrapper.text()).toContain("仅使用应用专属存储");
    expect(wrapper.text()).not.toContain("/data/user/0/io.github.superquail.quailcard");
    expect(wrapper.text()).not.toContain("更换…");
    expect(wrapper.findAll("button").some((button) => button.text() === "打开…")).toBe(false);
    wrapper.unmount();
  });
});
