import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import McpSettingsSection from "./McpSettingsSection.vue";

describe("MCP 设置小节", () => {
  test("展示运行中状态、端点与启停/开关/复制动作", async () => {
    const wrapper = mount(McpSettingsSection, {
      props: {
        settings: { autoStart: true, port: 27182, requireAuth: true },
        status: {
          running: true,
          endpoint: "http://127.0.0.1:27182/mcp",
          boundVault: "D:/Vault",
          authEnabled: true,
          error: null,
        },
        busy: false,
      },
    });
    try {
      expect(wrapper.text()).toContain("运行中（Streamable HTTP）");
      expect(wrapper.text()).toContain("http://127.0.0.1:27182/mcp");

      await wrapper.get('[aria-label="关闭打开知识库时自动启动 MCP"]').trigger("click");
      expect(wrapper.emitted("save-settings")?.[0]).toEqual([{ autoStart: false, port: 27182, requireAuth: true }]);

      await wrapper.get('button[title*="重新生成本机 Bearer Token"]').trigger("click");
      expect(wrapper.emitted("regenerate-token")).toEqual([[]]);

      const copyButtons = wrapper.findAll("button").filter((btn) => btn.text().includes("复制"));
      await copyButtons[0].trigger("click");
      await copyButtons[1].trigger("click");
      expect(wrapper.emitted("copy-config")).toEqual([["generic"], ["claude_code"]]);
    } finally {
      wrapper.unmount();
    }
  });

  test("越界端口禁用保存并提示范围错误，合法端口允许保存", async () => {
    const wrapper = mount(McpSettingsSection, {
      props: {
        settings: { autoStart: true, port: 27182, requireAuth: true },
        status: { running: false, endpoint: null, boundVault: null, authEnabled: true, error: null },
      },
    });
    try {
      const input = wrapper.get("#mcp-port-input");
      await input.setValue("80");
      expect(wrapper.text()).toContain("端口必须在 1024 到 65535 之间");
      const saveBtn = wrapper.findAll("button").find((btn) => btn.text().includes("保存"))!;
      expect(saveBtn.attributes("disabled")).toBeDefined();

      await input.setValue("28000");
      await saveBtn.trigger("click");
      expect(wrapper.emitted("save-settings")).toEqual([[{ autoStart: true, port: 28000, requireAuth: true }]]);
    } finally {
      wrapper.unmount();
    }
  });
});
