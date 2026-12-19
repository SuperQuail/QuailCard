<script setup lang="ts">
import { BookOpen, Bot, GraduationCap, Palette, Server, X } from "@lucide/vue";
import { nextTick, onMounted, ref, watch } from "vue";
import AgentSettings from "./settings/AgentSettings.vue";
import AppearanceSettings from "./settings/AppearanceSettings.vue";
import LibrarySettings from "./settings/LibrarySettings.vue";
import ModelSettings from "./settings/ModelSettings.vue";
import StudySettings from "./settings/StudySettings.vue";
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

const settingsScroll = ref<HTMLElement | null>(null);

/** 设置覆盖层：只负责 tab 导航与五个设置面板的装配，业务全部在子组件与 store。 */
const props = defineProps<{
  theme: ThemeId;
  fontSize: FontSizeId;
  editorLineWidth?: EditorLineWidthId;
  editorFontFamily?: EditorFontFamilyId;
  vaultPath: string;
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
  /** Android 归档导入/导出进行中。 */
  vaultArchiveBusy?: boolean;
  /** 外部指定进入设置时要定位的锚点：MCP 小节或工具页（含直达某个工具）。 */
  initialSection?: "mcp" | "tools" | "tools:bilibili" | null;
}>();

const emit = defineEmits<{
  close: [];
  "update-theme": [theme: ThemeId];
  "update-font-size": [size: FontSizeId];
  "update-editor-line-width": [width: EditorLineWidthId];
  "update-editor-font-family": [family: EditorFontFamilyId];
  "change-vault": [];
  "set-active-provider": [providerId: string];
  "set-vault-password": [password: string, done: (error?: string) => void];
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
  "import-vault-archive": [];
  "export-vault-archive": [];
}>();

type TabId = "appearance" | "agent" | "library" | "model" | "study";
const tab = ref<TabId>("appearance");

const tabs: Array<{ id: TabId; label: string; icon: typeof Palette }> = [
  { id: "appearance", label: "外观", icon: Palette },
  { id: "agent", label: "Agent", icon: Bot },
  { id: "library", label: "笔记库", icon: BookOpen },
  { id: "model", label: "模型", icon: Server },
  { id: "study", label: "学习", icon: GraduationCap },
];

/** 外部指定目标锚点（如点击底栏 MCP 状态、视频入口）时切到 Agent 页并滚动到对应小节。 */
function scrollToInitialSection(): void {
  if (props.initialSection === "mcp") {
    tab.value = "agent";
    void nextTick(() => {
      document.getElementById("mcp-settings-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
    return;
  }
  if (props.initialSection === "tools" || props.initialSection === "tools:bilibili") {
    tab.value = "agent";
    void nextTick(() => {
      document.getElementById("tools-settings-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  }
}

onMounted(scrollToInitialSection);
watch(() => props.initialSection, scrollToInitialSection);
</script>

<template>
  <div class="qc-safe-inset qc-vv-height fixed inset-0 z-70 flex flex-col bg-bg">
    <header class="flex h-11 shrink-0 items-center justify-between border-b border-hairline pr-2 pl-5">
      <h1 class="text-[13px] font-semibold">设置</h1>
      <button type="button" class="icon-btn" title="关闭设置" @click="emit('close')">
        <X :size="16" />
      </button>
    </header>

    <div class="flex min-h-0 flex-1">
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

      <div ref="settingsScroll" class="soft-scrollbar min-w-0 flex-1 overflow-y-auto">
        <div class="mx-auto w-full max-w-[640px] px-8 pt-6 pb-16">
          <div v-show="tab === 'appearance'">
            <AppearanceSettings
              :theme="theme"
              :font-size="fontSize"
              :editor-line-width="editorLineWidth"
              :editor-font-family="editorFontFamily"
              @update-theme="emit('update-theme', $event)"
              @update-font-size="emit('update-font-size', $event)"
              @update-editor-line-width="emit('update-editor-line-width', $event)"
              @update-editor-font-family="emit('update-editor-font-family', $event)"
            />
          </div>
          <div v-show="tab === 'library'">
            <LibrarySettings
              :vault-path="vaultPath"
              :vault-status="vaultStatus"
              :permanent-delete="permanentDelete"
              :update-links-on-rename="updateLinksOnRename"
              :attachment-folder="attachmentFolder"
              :attachment-folder-saving="attachmentFolderSaving"
              :attachment-folder-status="attachmentFolderStatus"
              :data-locations="dataLocations"
              :vault-archive-busy="vaultArchiveBusy"
              @change-vault="emit('change-vault')"
              @update-permanent-delete="emit('update-permanent-delete', $event)"
              @update-links-on-rename="emit('update-links-on-rename', $event)"
              @save-attachment-folder="emit('save-attachment-folder', $event)"
              @reveal-data-folder="emit('reveal-data-folder', $event)"
              @set-vault-password="(password, done) => emit('set-vault-password', password, done)"
              @import-vault-archive="emit('import-vault-archive')"
              @export-vault-archive="emit('export-vault-archive')"
            />
          </div>
          <div v-show="tab === 'study'">
            <StudySettings
              :ai-grading-enabled="aiGradingEnabled"
              :review-limits="reviewLimits"
              :voice-settings="voiceSettings"
              :providers="providers"
              @update-ai-grading="emit('update-ai-grading', $event)"
              @save-review-limits="emit('save-review-limits', $event)"
              @save-voice-settings="emit('save-voice-settings', $event)"
            />
          </div>
          <div v-show="tab === 'model'">
            <ModelSettings
              :providers="providers"
              :active-provider-id="activeProviderId"
              @set-active-provider="emit('set-active-provider', $event)"
            />
          </div>
          <div v-show="tab === 'agent'">
            <AgentSettings
              :mcp-settings="mcpSettings"
              :mcp-status="mcpStatus"
              :mcp-busy="mcpBusy"
              :open-tool="initialSection === 'tools:bilibili' ? 'bilibili' : null"
              @save-mcp-settings="emit('save-mcp-settings', $event)"
              @start-mcp="emit('start-mcp')"
              @stop-mcp="emit('stop-mcp')"
              @regenerate-mcp-token="emit('regenerate-mcp-token')"
              @copy-mcp-config="emit('copy-mcp-config', $event)"
            />
          </div>
        </div>
      </div>
      <VirtualScrollbar :target="settingsScroll" />
    </div>
  </div>
</template>
