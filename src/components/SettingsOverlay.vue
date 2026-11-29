<script setup lang="ts">
import { KeyRound, Monitor, Palette, Server, X } from "@lucide/vue";
import { ref } from "vue";

/** 设置内容列滚动容器：浮层滚动条与它同级。 */
const settingsScroll = ref<HTMLElement | null>(null);
import AppearanceSettings from "./settings/AppearanceSettings.vue";
import GeneralSettings from "./settings/GeneralSettings.vue";
import ModelSettings from "./settings/ModelSettings.vue";
import VaultSecuritySettings from "./settings/VaultSecuritySettings.vue";
import type {
  DataFolderTarget,
  DataLocations,
  EditorFontFamilyId,
  EditorLineWidthId,
  FontSizeId,
  McpClientConfigTarget,
  McpSettings,
  McpStatus,
  ProviderSummary,
  ReviewLimits,
  ThemeId,
  VaultStatus,
  VoiceSettings,
} from "../domain/types";
import VirtualScrollbar from "./VirtualScrollbar.vue";

/** 设置覆盖层：只负责 tab 导航与四个设置面板的装配，业务全部在子组件与 store。 */
defineProps<{
  theme: ThemeId;
  fontSize: FontSizeId;
  editorLineWidth?: EditorLineWidthId;
  editorFontFamily?: EditorFontFamilyId;
  vaultPath: string;
  recentVaults: string[];
  providers: ProviderSummary[];
  activeProviderId: string;
  vaultStatus: VaultStatus | null;
  aiGradingEnabled: boolean;
  reviewLimits?: ReviewLimits;
  voiceSettings?: VoiceSettings;
  mcpSettings?: McpSettings;
  mcpStatus?: McpStatus;
  mcpBusy?: boolean;
  permanentDelete: boolean;
  updateLinksOnRename: boolean;
  attachmentFolder: string;
  attachmentFolderSaving: boolean;
  attachmentFolderStatus: string;
  dataLocations: DataLocations;
}>();

const emit = defineEmits<{
  close: [];
  "update-theme": [theme: ThemeId];
  "update-font-size": [size: FontSizeId];
  "update-editor-line-width": [width: EditorLineWidthId];
  "update-editor-font-family": [family: EditorFontFamilyId];
  "change-vault": [];
  "open-recent-vault": [path: string];
  "set-active-provider": [providerId: string];
  "set-vault-password": [password: string];
  "update-ai-grading": [enabled: boolean];
  "save-review-limits": [limits: ReviewLimits];
  "save-voice-settings": [settings: VoiceSettings];
  "save-mcp-settings": [settings: McpSettings];
  "start-mcp": [];
  "stop-mcp": [];
  "regenerate-mcp-token": [];
  "copy-mcp-config": [target: McpClientConfigTarget];
  "update-permanent-delete": [enabled: boolean];
  "update-links-on-rename": [enabled: boolean];
  "save-attachment-folder": [attachmentFolder: string];
  "reveal-data-folder": [target: DataFolderTarget];
}>();

type TabId = "general" | "appearance" | "model" | "vault";
const tab = ref<TabId>("general");

/** 设置类别定义：导航渲染与 tab 切换共用。 */
const tabs: Array<{ id: TabId; label: string; icon: typeof Monitor }> = [
  { id: "general", label: "通用", icon: Monitor },
  { id: "appearance", label: "外观", icon: Palette },
  { id: "model", label: "模型", icon: Server },
  { id: "vault", label: "安全", icon: KeyRound },
];
</script>

<template>
  <!-- 设置：占满窗口的视图，左侧类别栏 + 右侧内容列（Obsidian 形态） -->
  <div class="fixed inset-0 z-70 flex flex-col bg-bg">
    <header class="flex h-11 shrink-0 items-center justify-between border-b border-hairline pr-2 pl-5">
      <h1 class="text-[13px] font-semibold">设置</h1>
      <button type="button" class="icon-btn" title="关闭设置" @click="emit('close')">
        <X :size="16" />
      </button>
    </header>

    <div class="flex min-h-0 flex-1">
      <!-- 类别栏 -->
      <nav class="w-[188px] shrink-0 space-y-0.5 overflow-y-auto border-r border-hairline bg-bg-side p-2" aria-label="设置类别">
        <button
          v-for="item in tabs"
          :key="item.id"
          type="button"
          class="flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left text-[12px] transition"
          :class="tab === item.id ? 'bg-bg-active font-medium text-accent-strong' : 'text-ink-2 hover:bg-bg-hover'"
          @click="tab = item.id"
        >
          <component :is="item.icon" :size="14" :stroke-width="1.8" />{{ item.label }}
        </button>
      </nav>

      <!-- 内容列 -->
      <div ref="settingsScroll" class="soft-scrollbar min-w-0 flex-1 overflow-y-auto">
        <div class="mx-auto w-full max-w-[640px] px-8 pt-6 pb-16">
          <GeneralSettings
            v-if="tab === 'general'"
            :vault-path="vaultPath"
            :recent-vaults="recentVaults"
            :ai-grading-enabled="aiGradingEnabled"
            :review-limits="reviewLimits"
            :voice-settings="voiceSettings"
            :mcp-settings="mcpSettings"
            :mcp-status="mcpStatus"
            :mcp-busy="mcpBusy"
            :providers="providers"
            :permanent-delete="permanentDelete"
            :update-links-on-rename="updateLinksOnRename"
            :attachment-folder="attachmentFolder"
            :attachment-folder-saving="attachmentFolderSaving"
            :attachment-folder-status="attachmentFolderStatus"
            :data-locations="dataLocations"
            @change-vault="emit('change-vault')"
            @open-recent-vault="emit('open-recent-vault', $event)"
            @update-ai-grading="emit('update-ai-grading', $event)"
            @save-review-limits="emit('save-review-limits', $event)"
            @save-voice-settings="emit('save-voice-settings', $event)"
            @save-mcp-settings="emit('save-mcp-settings', $event)"
            @start-mcp="emit('start-mcp')"
            @stop-mcp="emit('stop-mcp')"
            @regenerate-mcp-token="emit('regenerate-mcp-token')"
            @copy-mcp-config="emit('copy-mcp-config', $event)"
            @update-permanent-delete="emit('update-permanent-delete', $event)"
            @update-links-on-rename="emit('update-links-on-rename', $event)"
            @save-attachment-folder="emit('save-attachment-folder', $event)"
            @reveal-data-folder="emit('reveal-data-folder', $event)"
          />
          <AppearanceSettings
            v-else-if="tab === 'appearance'"
            :theme="theme"
            :font-size="fontSize"
            :editor-line-width="editorLineWidth"
            :editor-font-family="editorFontFamily"
            @update-theme="emit('update-theme', $event)"
            @update-font-size="emit('update-font-size', $event)"
            @update-editor-line-width="emit('update-editor-line-width', $event)"
            @update-editor-font-family="emit('update-editor-font-family', $event)"
          />
          <ModelSettings
            v-else-if="tab === 'model'"
            :providers="providers"
            :active-provider-id="activeProviderId"
            @set-active-provider="emit('set-active-provider', $event)"
          />
          <VaultSecuritySettings
            v-else
            :vault-status="vaultStatus"
            @set-vault-password="emit('set-vault-password', $event)"
          />
        </div>
      </div>
      <VirtualScrollbar :target="settingsScroll" />
    </div>
  </div>
</template>
