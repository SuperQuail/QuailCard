<script setup lang="ts">
import type { McpClientConfigTarget, McpSettings, McpStatus } from "../../domain/types";
import McpSettingsSection from "./McpSettingsSection.vue";
import ToolsSettings from "./ToolsSettings.vue";

/**
 * Agent 设置：本机 MCP 服务、工具入口与后续接入的第三方 MCP 都归这一页。
 * 契约：只做装配，MCP 表单与工具列表由子组件持有，动作原样上抛。
 */
withDefaults(defineProps<{
  mcpSettings?: McpSettings;
  mcpStatus?: McpStatus;
  mcpBusy?: boolean;
}>(), {
  mcpSettings: () => ({ autoStart: true, port: 27182, requireAuth: true }),
  mcpStatus: () => ({ running: false, endpoint: null, boundVault: null, authEnabled: true, error: null }),
  mcpBusy: false,
});

const emit = defineEmits<{
  "save-mcp-settings": [settings: McpSettings];
  "start-mcp": [];
  "stop-mcp": [];
  "regenerate-mcp-token": [];
  "copy-mcp-config": [target: McpClientConfigTarget];
  /** 工具的具体配置不在 Agent 正文里展开，由设置覆盖层打开独立子页。 */
  "open-tool": [toolId: "bilibili"];
}>();
</script>

<template>
  <h2 class="text-[16px] font-semibold">Agent</h2>

  <McpSettingsSection
    :settings="mcpSettings"
    :status="mcpStatus"
    :busy="mcpBusy"
    @save-settings="emit('save-mcp-settings', $event)"
    @start-server="emit('start-mcp')"
    @stop-server="emit('stop-mcp')"
    @regenerate-token="emit('regenerate-mcp-token')"
    @copy-config="emit('copy-mcp-config', $event)"
  />

  <div id="tools-settings-section">
    <ToolsSettings @open-tool="emit('open-tool', $event)" />
  </div>
</template>
