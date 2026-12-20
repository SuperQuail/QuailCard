import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import AgentSettings from "./AgentSettings.vue";

/** 工具入口桩：点击配置时上抛工具标识，具体配置页由设置覆盖层负责。 */
const toolsStub = {
  emits: ["open-tool"],
  template: `<button type="button" data-testid="open-bilibili" @click="$emit('open-tool', 'bilibili')">配置</button>`,
};

describe("Agent 设置", () => {
  test("工具入口保留在 Agent 页，并把打开工具配置的事件传给覆盖层", async () => {
    const wrapper = mount(AgentSettings, {
      global: { stubs: { McpSettingsSection: true, ToolsSettings: toolsStub } },
    });
    expect(wrapper.find("#tools-settings-section").exists()).toBe(true);
    await wrapper.get('[data-testid="open-bilibili"]').trigger("click");
    expect(wrapper.emitted("open-tool")).toEqual([["bilibili"]]);
    wrapper.unmount();
  });
});
