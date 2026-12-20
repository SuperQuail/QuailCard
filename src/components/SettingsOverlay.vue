<script setup lang="ts">
import { BookOpen, Bot, ChevronLeft, ChevronRight, GraduationCap, Palette, Server, X } from "@lucide/vue";
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import AgentSettings from "./settings/AgentSettings.vue";
import AppearanceSettings from "./settings/AppearanceSettings.vue";
import BilibiliToolSettings from "./settings/BilibiliToolSettings.vue";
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

/** 设置覆盖层：负责分类导航、五个设置面板与工具配置子页的装配，业务全部在子组件与 store。 */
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

type ToolPage = "bilibili";
/** 工具的具体配置是独立子页：null 表示 Agent 的 MCP 与工具列表。 */
const toolPage = ref<ToolPage | null>(null);
/** 打开工具子页前 Agent 正文的滚动位置，返回时恢复。 */
let agentScrollTop = 0;

/** 窄屏断点与主界面的移动抽屉一致；手机上不能沿用左右两栏，否则设置正文只剩半屏。 */
function readNarrow(): boolean {
  return typeof window === "undefined" ? false : window.innerWidth < 768;
}

const narrow = ref(readNarrow());
/** 窄屏先显示分类列表，点选分类后进入单页详情；桌面端该状态不参与布局。 */
const mobileListVisible = ref(narrow.value && !props.initialSection);

/** 窗口跨过断点时回到分类列表，避免详情留在已经变化的宽窄布局里。 */
function onWindowResize(): void {
  const next = readNarrow();
  if (next === narrow.value) return;
  narrow.value = next;
  mobileListVisible.value = next && !props.initialSection && toolPage.value === null;
}

/** 选择分类：窄屏进入详情并回到内容顶部，桌面端照旧只切换右侧面板。 */
function selectTab(id: TabId): void {
  tab.value = id;
  const leavingToolPage = toolPage.value !== null;
  toolPage.value = null;
  if (!narrow.value && !leavingToolPage) return;
  if (narrow.value) mobileListVisible.value = false;
  void nextTick(() => {
    if (settingsScroll.value) settingsScroll.value.scrollTop = 0;
  });
}

/** 窄屏详情返回分类列表；列表重新显示时回到顶部。 */
function backToCategories(): void {
  mobileListVisible.value = true;
  void nextTick(() => {
    if (settingsScroll.value) settingsScroll.value.scrollTop = 0;
  });
}

/** 打开工具配置的独立子页：正文只显示该工具配置，不再露出 Agent 的 MCP 与工具列表。 */
function openToolPage(tool: ToolPage): void {
  agentScrollTop = settingsScroll.value?.scrollTop ?? 0;
  toolPage.value = tool;
  mobileListVisible.value = false;
  void nextTick(() => {
    if (settingsScroll.value) settingsScroll.value.scrollTop = 0;
  });
}

/** 工具配置页返回 Agent 页，并恢复打开前的滚动位置。 */
function backToAgent(): void {
  toolPage.value = null;
  void nextTick(() => {
    if (settingsScroll.value) settingsScroll.value.scrollTop = agentScrollTop;
  });
}

/** 外部指定目标锚点（如点击底栏 MCP 状态、视频入口）时切到对应设置页或工具配置子页。 */
function scrollToInitialSection(): void {
  if (props.initialSection === "mcp") {
    tab.value = "agent";
    toolPage.value = null;
    mobileListVisible.value = false;
    void nextTick(() => {
      document.getElementById("mcp-settings-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
    return;
  }
  if (props.initialSection === "tools") {
    tab.value = "agent";
    toolPage.value = null;
    mobileListVisible.value = false;
    void nextTick(() => {
      document.getElementById("tools-settings-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
    return;
  }
  if (props.initialSection === "tools:bilibili") {
    tab.value = "agent";
    toolPage.value = "bilibili";
    mobileListVisible.value = false;
    void nextTick(() => {
      if (settingsScroll.value) settingsScroll.value.scrollTop = 0;
    });
  }
}

/** 返回键：工具配置页先退回 Agent，窄屏分类详情再退回分类列表；返回 false 时由壳层关闭设置。 */
function handleSettingsBack(): boolean {
  if (toolPage.value) {
    backToAgent();
    return true;
  }
  if (narrow.value && !mobileListVisible.value) {
    backToCategories();
    return true;
  }
  return false;
}

defineExpose({ handleSettingsBack });

onMounted(() => {
  window.addEventListener("resize", onWindowResize);
  scrollToInitialSection();
});
onBeforeUnmount(() => window.removeEventListener("resize", onWindowResize));
watch(() => props.initialSection, scrollToInitialSection);
</script>

<template>
  <div class="qc-safe-inset qc-vv-height fixed inset-0 z-70 flex flex-col bg-bg">
    <header class="flex h-11 shrink-0 items-center justify-between border-b border-hairline pr-2 pl-5 max-md:pr-1 max-md:pl-4">
      <h1 class="text-[13px] font-semibold max-md:text-[16px]">设置</h1>
      <button type="button" class="icon-btn max-md:size-10" title="关闭设置" @click="emit('close')">
        <X :size="16" />
      </button>
    </header>

    <div class="flex min-h-0 flex-1">
      <nav
        v-show="!narrow || mobileListVisible"
        data-testid="settings-nav"
        class="w-[188px] shrink-0 space-y-0.5 overflow-y-auto border-r border-hairline bg-bg-side p-2 max-md:mx-auto max-md:w-full max-md:max-w-[560px] max-md:flex-1 max-md:space-y-1 max-md:border-r-0 max-md:bg-bg max-md:p-4"
        aria-label="设置类别"
      >
        <button
          v-for="item in tabs"
          :key="item.id"
          type="button"
          class="flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left text-[12px] transition max-md:gap-3 max-md:rounded-lg max-md:px-3.5 max-md:py-3 max-md:text-[14px]"
          :class="tab === item.id ? 'bg-bg-active font-medium text-accent-strong' : 'text-ink-2 hover:bg-bg-hover'"
          @click="selectTab(item.id)"
        >
          <component :is="item.icon" :size="14" :stroke-width="1.8" class="shrink-0 max-md:size-[18px]" />
          <span class="tab-label min-w-0 flex-1 truncate">{{ item.label }}</span>
          <ChevronRight :size="16" class="hidden shrink-0 text-ink-3 max-md:block" />
        </button>
      </nav>

      <div v-show="!narrow || !mobileListVisible" ref="settingsScroll" data-testid="settings-content" class="soft-scrollbar min-w-0 flex-1 overflow-y-auto">
        <div class="mx-auto w-full max-w-[640px] px-8 pt-6 pb-16 max-md:px-4 max-md:pt-4 max-md:pb-12">
          <button
            v-if="toolPage !== null"
            type="button"
            class="-ml-2 mb-1 inline-flex h-10 items-center gap-0.5 rounded-md px-2 text-[12px] text-ink-2 transition active:bg-bg-hover"
            aria-label="返回 Agent"
            @click="backToAgent"
          >
            <ChevronLeft :size="18" />返回 Agent
          </button>
          <button
            v-else-if="narrow && !mobileListVisible"
            type="button"
            class="-ml-2 mb-1 inline-flex h-10 items-center gap-0.5 rounded-md px-2 text-[12px] text-ink-2 transition active:bg-bg-hover"
            aria-label="返回设置分类"
            @click="backToCategories"
          >
            <ChevronLeft :size="18" />返回
          </button>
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
            <div v-show="toolPage === null" data-testid="agent-main">
              <AgentSettings
                :mcp-settings="mcpSettings"
                :mcp-status="mcpStatus"
                :mcp-busy="mcpBusy"
                @save-mcp-settings="emit('save-mcp-settings', $event)"
                @start-mcp="emit('start-mcp')"
                @stop-mcp="emit('stop-mcp')"
                @regenerate-mcp-token="emit('regenerate-mcp-token')"
                @copy-mcp-config="emit('copy-mcp-config', $event)"
                @open-tool="openToolPage"
              />
            </div>
            <div v-if="toolPage === 'bilibili'" data-testid="tool-detail-page">
              <h2 class="text-[16px] font-semibold">视频转笔记</h2>
              <BilibiliToolSettings />
            </div>
          </div>
        </div>
      </div>
      <VirtualScrollbar :target="settingsScroll" />
    </div>
  </div>
</template>
