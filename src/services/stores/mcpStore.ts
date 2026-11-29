import { ref } from "vue";
import * as backend from "../../api/backend";
import type { McpClientConfigTarget, McpSettings, McpStatus } from "../../domain/types";

/**
 * 本机 MCP 域 store：仅维护 MCP 设置、运行态与启停/复制操作。
 *
 * 安全契约：不在前端 store 中保存任何 Bearer Token 明文。
 */
export const DEFAULT_MCP_SETTINGS: McpSettings = {
  autoStart: true,
  port: 27182,
  requireAuth: true,
};

export const mcpSettings = ref<McpSettings>({ ...DEFAULT_MCP_SETTINGS });
export const mcpStatus = ref<McpStatus>({
  running: false,
  endpoint: null,
  boundVault: null,
  authEnabled: true,
  error: null,
});
export const mcpBusy = ref(false);

/** 应用从启动数据或后端返回的 MCP 设置。 */
export function applyMcpSettings(settings?: McpSettings | null): void {
  if (!settings) return;
  mcpSettings.value = { ...settings };
}

/** 同步后端事件或命令返回的最新 MCP 运行态。 */
export function applyMcpStatus(status: McpStatus): void {
  mcpStatus.value = { ...status };
}

/** 主动向后端查询当前 MCP 运行态。 */
export async function refreshMcpStatus(): Promise<void> {
  mcpStatus.value = await backend.getMcpStatus();
}

/** 保存 MCP 设置并同步刷新运行态。 */
export async function saveMcpSettings(next: McpSettings): Promise<void> {
  mcpBusy.value = true;
  try {
    mcpSettings.value = await backend.setMcpSettings(next);
    mcpStatus.value = await backend.getMcpStatus();
  } finally {
    mcpBusy.value = false;
  }
}

/** 手动启动或重启本机 MCP 服务。 */
export async function startMcpServer(): Promise<void> {
  mcpBusy.value = true;
  try {
    mcpStatus.value = await backend.startMcpServer();
  } finally {
    mcpBusy.value = false;
  }
}

/** 手动停止本机 MCP 服务。 */
export async function stopMcpServer(): Promise<void> {
  mcpBusy.value = true;
  try {
    mcpStatus.value = await backend.stopMcpServer();
  } finally {
    mcpBusy.value = false;
  }
}

/** 轮换本机 MCP Bearer Token。 */
export async function regenerateMcpToken(): Promise<void> {
  mcpBusy.value = true;
  try {
    await backend.regenerateMcpToken();
  } finally {
    mcpBusy.value = false;
  }
}

/** 委托后端将客户端配置写入系统剪贴板。 */
export async function copyMcpClientConfig(target: McpClientConfigTarget): Promise<void> {
  await backend.copyMcpClientConfig(target);
}
