<!----------------------------------------------------------------
 本机 MCP 服务设置区：展示监听状态与端点、自动启动/端口/鉴权开关，
 以及通过后端直接写入剪贴板的客户端配置复制与 Token 轮换入口。
 ---------------------------------------------------------------->
<script setup lang="ts">
import { Copy, Play, RefreshCw, Save, Square, Terminal } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { McpClientConfigTarget, McpSettings, McpStatus } from "../../domain/types";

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
  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">MCP 服务（外部 Agent 接入）</p>

    <div class="setting-row items-start">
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
        <p v-else class="mt-1 text-[11px] text-ink-3">仅监听本机 127.0.0.1 回环地址，供 Claude Code、Cursor、Codex 等外部客户端读写当前知识库与卡片</p>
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
      <div>
        <p class="text-[12px] font-medium">打开文件夹时自动启动 MCP</p>
        <p class="mt-0.5 text-[11px] text-ink-3">选择或切换知识库后自动监听并原地热切换，离开知识库时自动停止</p>
      </div>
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

    <div class="setting-row items-start">
      <div class="min-w-0 flex-1">
        <label for="mcp-port-input" class="text-[12px] font-medium">本机监听端口</label>
        <p class="mt-0.5 text-[11px] text-ink-3">范围 1024–65535；服务运行中保存新端口会自动平滑重启</p>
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
        <p class="mt-0.5 text-[11px] text-ink-3">推荐保持开启；Token 独立存于本机配置目录，复制配置时由后端直接写入剪贴板</p>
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

    <div class="setting-row items-start">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">快速复制外部客户端配置</p>
        <p class="mt-0.5 text-[11px] text-ink-3">自动包含当前端口与 Bearer Token，直接粘贴到目标客户端即可使用</p>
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
  </section>
</template>
