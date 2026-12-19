<script setup lang="ts">
import type { McpClientConfigTarget, McpSettings, McpStatus } from "../../domain/types";
import McpSettingsSection from "./McpSettingsSection.vue";
import ToolsSettings from "./ToolsSettings.vue";

/**
 * Agent 设置：本机 MCP 服务、工具（视频转笔记）与后续接入的第三方 MCP 都归这一页。
 * 契约：只做装配，MCP 表单与工具配置由子组件持有，动作原样上抛。
 */
withDefaults(defineProps<{
  mcpSettings?: McpSettings;
  mcpStatus?: McpStatus;
  mcpBusy?: boolean;
  /** 外部指定要直达的工具；null 表示停留在工具列表。 */
  openTool?: "bilibili" | null;
}>(), {
  mcpSettings: () => ({ autoStart: true, port: 27182, requireAuth: true }),
  mcpStatus: () => ({ running: false, endpoint: null, boundVault: null, authEnabled: true, error: null }),
  mcpBusy: false,
  openTool: null,
});

const emit = defineEmits<{
  "save-mcp-settings": [settings: McpSettings];
  "start-mcp": [];
  "stop-mcp": [];
  "regenerate-mcp-token": [];
  "copy-mcp-config": [target: McpClientConfigTarget];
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
    <ToolsSettings :open-tool="openTool" />
  </div>
</template>
