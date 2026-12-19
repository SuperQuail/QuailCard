import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import SettingsSection from "./SettingsSection.vue";

describe("设置小节", () => {
  test("标题与行容器分离，行内容走插槽", () => {
    const wrapper = mount(SettingsSection, {
      props: { title: "主题" },
      slots: { default: '<div class="setting-row">界面主题</div>' },
    });
    expect(wrapper.get(".setting-section-title").text()).toBe("主题");
    expect(wrapper.get(".setting-rows").text()).toBe("界面主题");
    wrapper.unmount();
  });

  test("外部属性落到小节根节点，供锚点定位使用", () => {
    const wrapper = mount(SettingsSection, { props: { title: "MCP 服务", id: "mcp-settings-section" } });
    expect(wrapper.get("section").attributes("id")).toBe("mcp-settings-section");
    wrapper.unmount();
  });
});
