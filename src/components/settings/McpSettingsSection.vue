<script setup lang="ts">
import { Copy, Play, RefreshCw, Save, Square, Terminal } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { McpClientConfigTarget, McpSettings, McpStatus } from "../../domain/types";
import SettingsSection from "./SettingsSection.vue";

const props = withDefaults(defineProps<{
  settings?: McpSettings;
  status?: McpStatus;
  busy?: boolean;
}>(), {
  settings: () => ({ autoStart: true, port: 27182, requireAuth: true }),
  status: () => ({ running: false, endpoint: null, boundVault: null, authEnabled: true, error: null }),
  busy: false,
});

const emit = defineEmits<{
  "save-settings": [settings: McpSettings];
  "start-server": [];
  "stop-server": [];
  "regenerate-token": [];
  "copy-config": [target: McpClientConfigTarget];
}>();

const portDraft = ref(props.settings.port);

/** 外部设置变化时同步端口草稿，避免界面与持久化值漂移。 */
watch(() => props.settings.port, (port) => {
  portDraft.value = port;
});

/** 端口输入是否相对已保存值发生合法改动。 */
const portDirty = computed(() => {
  const numeric = Math.trunc(Number(portDraft.value));
  return Number.isFinite(numeric) && numeric !== props.settings.port;
});

/** 端口是否处于允许的非特权端口范围。 */
const portValid = computed(() => {
  const numeric = Math.trunc(Number(portDraft.value));
  return Number.isInteger(numeric) && numeric >= 1024 && numeric <= 65535;
});

/** 展示用端点文本：未启动时按配置端口预览。 */
const displayEndpoint = computed(() => props.status.endpoint ?? `http://127.0.0.1:${props.settings.port}/mcp`);

/** 提交更新后的 MCP 开关。 */
function updateSettings(patch: Partial<McpSettings>): void {
  emit("save-settings", { ...props.settings, ...patch });
}

/** 校验并保存端口修改。 */
function savePort(): void {
  if (!portValid.value) return;
  const port = Math.trunc(Number(portDraft.value));
  portDraft.value = port;
  updateSettings({ port });
}
</script>

<template>
  <SettingsSection id="mcp-settings-section" title="MCP 服务">
    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2">
          <span
            class="inline-block size-2 shrink-0 rounded-full"
            :class="status.running ? 'bg-success' : status.error ? 'bg-danger' : 'bg-ink-3/40'"
          />
          <p class="text-[12px] font-medium">
            {{ status.running ? "运行中（Streamable HTTP）" : status.error ? "启动异常" : "已停止" }}
          </p>
        </div>
        <p class="mt-1 truncate font-mono text-[11px] text-ink-2" :title="displayEndpoint">{{ displayEndpoint }}</p>
        <p v-if="status.error" class="mt-1 text-[11px] text-danger">{{ status.error }}</p>
      </div>
      <div class="flex shrink-0 items-center gap-1.5">
        <button
          v-if="!status.running"
          type="button"
          class="primary-btn shrink-0"
          :disabled="busy"
          @click="emit('start-server')"
        >
          <Play :size="12" />启动
        </button>
        <button
          v-else
          type="button"
          class="ghost-btn shrink-0 border border-hairline"
          :disabled="busy"
          @click="emit('stop-server')"
        >
          <Square :size="11" />停止
        </button>
      </div>
    </div>

    <div class="setting-row">
      <p class="text-[12px] font-medium">打开知识库时自动启动 MCP</p>
      <button
        type="button"
        role="switch"
        :aria-checked="settings.autoStart"
        class="toggle-switch"
        :class="{ 'is-on': settings.autoStart }"
        :aria-label="settings.autoStart ? '关闭打开知识库时自动启动 MCP' : '开启打开知识库时自动启动 MCP'"
        :disabled="busy"
        @click="updateSettings({ autoStart: !settings.autoStart })"
      ></button>
    </div>

    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <label for="mcp-port-input" class="text-[12px] font-medium">本机监听端口</label>
        <div class="mt-2 flex items-center gap-2">
          <input
            id="mcp-port-input"
            v-model.number="portDraft"
            type="number"
            min="1024"
            max="65535"
            class="field-input w-32 text-[12px]"
            aria-label="MCP 本机监听端口"
            @keydown.enter="savePort"
          />
          <button
            type="button"
            class="primary-btn shrink-0"
            :disabled="busy || !portDirty || !portValid"
            @click="savePort"
          >
            <Save :size="12" />保存
          </button>
        </div>
        <p v-if="!portValid" class="mt-1 text-[11px] text-danger">端口必须在 1024 到 65535 之间</p>
      </div>
    </div>

    <div class="setting-row">
      <div class="min-w-0 flex-1 pr-3">
        <p class="text-[12px] font-medium">要求 Bearer Token 鉴权</p>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <button
          v-if="settings.requireAuth"
          type="button"
          class="ghost-btn border border-hairline"
          :disabled="busy"
          title="重新生成本机 Bearer Token，旧 Token 立即失效"
          @click="emit('regenerate-token')"
        >
          <RefreshCw :size="11" />重置 Token
        </button>
        <button
          type="button"
          role="switch"
          :aria-checked="settings.requireAuth"
          class="toggle-switch"
          :class="{ 'is-on': settings.requireAuth }"
          :aria-label="settings.requireAuth ? '关闭 MCP Bearer Token 鉴权' : '开启 MCP Bearer Token 鉴权'"
          :disabled="busy"
          @click="updateSettings({ requireAuth: !settings.requireAuth })"
        ></button>
      </div>
    </div>

    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">快速复制客户端配置</p>
        <div class="mt-2.5 flex flex-wrap gap-2">
          <button type="button" class="ghost-btn border border-hairline" @click="emit('copy-config', 'generic')">
            <Copy :size="11" />复制通用 JSON 配置
          </button>
          <button type="button" class="ghost-btn border border-hairline" @click="emit('copy-config', 'claude_code')">
            <Terminal :size="11" />复制 Claude Code 命令
          </button>
          <button type="button" class="ghost-btn border border-hairline" @click="emit('copy-config', 'endpoint_only')">
            <Copy :size="11" />仅复制地址
          </button>
        </div>
      </div>
    </div>
  </SettingsSection>
</template>
