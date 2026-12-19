import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import AndroidVaultSetup from "./AndroidVaultSetup.vue";

describe("AndroidVaultSetup", () => {
  test("无 Vault 时只提供导入 ZIP 与新建空白，不出现路径输入/浏览/最近列表", async () => {
    const wrapper = mount(AndroidVaultSetup, { props: { hasVault: false } });
    expect(wrapper.text()).toContain("从 ZIP 导入 Vault");
    expect(wrapper.text()).toContain("新建空白 Vault");
    expect(wrapper.find("input").exists()).toBe(false);
    expect(wrapper.text()).not.toContain("最近打开");
    expect(wrapper.text()).not.toContain("浏览");
    await wrapper.findAll("button").find((item) => item.text().includes("从 ZIP 导入"))!.trigger("click");
    await wrapper.findAll("button").find((item) => item.text().includes("新建空白"))!.trigger("click");
    expect(wrapper.emitted("import-vault")).toEqual([[]]);
    expect(wrapper.emitted("create-vault")).toEqual([[]]);
    wrapper.unmount();
  });

  test("已有 Vault 时优先打开，导入入口明确提示替换现有 Vault", async () => {
    const wrapper = mount(AndroidVaultSetup, { props: { hasVault: true } });
    expect(wrapper.text()).toContain("打开我的知识库");
    expect(wrapper.text()).toContain("替换现有 Vault");
    expect(wrapper.text()).not.toContain("新建空白 Vault");
    await wrapper.find("button.primary-btn").trigger("click");
    expect(wrapper.emitted("open-vault")).toEqual([[]]);
    wrapper.unmount();
  });

  test("opening 时所有按钮禁用并展示错误", () => {
    const wrapper = mount(AndroidVaultSetup, { props: { hasVault: true, opening: true, error: "导入失败" } });
    expect(wrapper.text()).toContain("导入失败");
    expect(wrapper.findAll("button").every((button) => button.attributes("disabled") !== undefined)).toBe(true);
    wrapper.unmount();
  });
});
