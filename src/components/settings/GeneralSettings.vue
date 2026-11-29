<!----------------------------------------------------------------
 通用设置：Vault（路径/最近列表/附件目录）、数据位置与复习偏好。
 全部动作上抛，组件不自持业务；主题与字号见 AppearanceSettings。
---------------------------------------------------------------->
<script setup lang="ts">
import { Clock3, Database, FolderOpen, FolderTree, Save } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { AsrEngineId, DataLocations, McpClientConfigTarget, McpSettings, McpStatus, ProviderSummary, ReviewLimits, VoiceSettings } from "../../domain/types";
import McpSettingsSection from "./McpSettingsSection.vue";

const props = withDefaults(defineProps<{
  vaultPath: string;
  recentVaults: string[];
  aiGradingEnabled: boolean;
  /** 每日复习上限偏好（0 表示不限）。 */
  reviewLimits?: ReviewLimits;
  /** 语音口述与模拟面试设置。 */
  voiceSettings?: VoiceSettings;
  /** 本机 MCP 服务配置与运行态。 */
  mcpSettings?: McpSettings;
  mcpStatus?: McpStatus;
  mcpBusy?: boolean;
  /** 已配置的模型供应商列表，供独立绑定语音识别供应商（不强绑定当前 AI 判分模型）。 */
  providers?: ProviderSummary[];
  /** 删除笔记时是否跳过系统回收站（全局设置）。 */
  permanentDelete: boolean;
  /** 改名/移动笔记时是否自动改写其他笔记里的双链（全局设置）。 */
  updateLinksOnRename: boolean;
  attachmentFolder: string;
  attachmentFolderSaving: boolean;
  attachmentFolderStatus: string;
  dataLocations: DataLocations;
}>(), {
  reviewLimits: () => ({ dailyNewLimit: 25, dailyReviewLimit: 150 }),
  voiceSettings: () => ({ asrEngine: "deepseek", asrProviderId: null, autoSubmitAfterVoice: false, ttsEnabled: false }),
  mcpSettings: () => ({ autoStart: true, port: 27182, requireAuth: true }),
  mcpStatus: () => ({ running: false, endpoint: null, boundVault: null, authEnabled: true, error: null }),
  mcpBusy: false,
  providers: () => [],
});

const emit = defineEmits<{
  "change-vault": [];
  "open-recent-vault": [path: string];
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
  "reveal-data-folder": [target: "cards" | "config"];
}>();

const attachmentFolderDraft = ref(props.attachmentFolder);
const dailyNewDraft = ref(props.reviewLimits.dailyNewLimit);
const dailyReviewDraft = ref(props.reviewLimits.dailyReviewLimit);

/** Vault 配置变化时替换草稿，避免跨 Vault 串值。 */
watch(() => props.attachmentFolder, (value) => {
  attachmentFolderDraft.value = value;
});

/** 外部上限更新时同步本地输入框。 */
watch(() => props.reviewLimits, (limits) => {
  dailyNewDraft.value = limits.dailyNewLimit;
  dailyReviewDraft.value = limits.dailyReviewLimit;
}, { deep: true });

/** 将用户输入归一化为非负整数后提交保存。 */
function saveLimits(): void {
  const dailyNewLimit = Math.max(0, Math.min(9999, Math.trunc(Number(dailyNewDraft.value) || 0)));
  const dailyReviewLimit = Math.max(0, Math.min(9999, Math.trunc(Number(dailyReviewDraft.value) || 0)));
  dailyNewDraft.value = dailyNewLimit;
  dailyReviewDraft.value = dailyReviewLimit;
  emit("save-review-limits", { dailyNewLimit, dailyReviewLimit });
}

/** 上限草稿是否相对已保存值发生变化。 */
const limitsDirty = computed(() => (
  dailyNewDraft.value !== props.reviewLimits.dailyNewLimit
  || dailyReviewDraft.value !== props.reviewLimits.dailyReviewLimit
));

/** 已配置 API Key 的供应商列表，用于语音识别独立绑定。 */
const apiKeyProviders = computed(() => props.providers.filter((item) => item.hasApiKey));

/** 即时更新某项语音模拟面试偏好并上抛保存。 */
function updateVoice(patch: Partial<VoiceSettings>): void {
  emit("save-voice-settings", { ...props.voiceSettings, ...patch });
}

/** 当前 Vault 之外的最近列表，点击即切换。 */
const otherRecents = computed(() =>
  props.recentVaults.filter((path) => path !== props.vaultPath).slice(0, 5),
);

/** 卡片数据目录的短展示名（vault 名 + .quailcard）。 */
const cardsDirLabel = computed(() => {
  const name = props.vaultPath.split(/[\\/]/).filter(Boolean).pop() ?? "";
  return name ? `${name}/.quailcard` : "未打开 Vault";
});
</script>

<template>
  <h2 class="text-[16px] font-semibold">通用</h2>

  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">Vault</p>
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">Vault 文件夹</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3">
          <FolderOpen :size="12" class="shrink-0" />{{ vaultPath || "未选择" }}
        </p>
      </div>
      <button type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('change-vault')">更换…</button>
    </div>
    <div v-if="otherRecents.length > 0" class="setting-row items-start">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">最近打开</p>
        <p class="mt-0.5 text-[11px] text-ink-3">点击直接切换到对应知识库</p>
        <div class="mt-2 space-y-1">
          <button
            v-for="path in otherRecents"
            :key="path"
            type="button"
            class="flex w-full items-center gap-2 rounded-lg border border-hairline bg-bg-paper px-3 py-1.5 text-left transition hover:border-accent"
            @click="emit('open-recent-vault', path)"
          >
            <Clock3 :size="12" class="shrink-0 text-ink-3" />
            <span class="min-w-0 truncate text-[11px] text-ink-2">{{ path }}</span>
          </button>
        </div>
      </div>
    </div>
    <div class="setting-row items-start">
      <div class="min-w-0 flex-1">
        <label for="attachment-folder" class="text-[12px] font-medium">图片附件文件夹</label>
        <p class="mt-0.5 text-[11px] text-ink-3">相对于当前 Vault，粘贴和拖入的图片将保存到这里</p>
        <div class="mt-2 flex items-center gap-2">
          <input id="attachment-folder" v-model="attachmentFolderDraft" class="field-input" placeholder="attachments" @keydown.enter="emit('save-attachment-folder', attachmentFolderDraft)" />
          <button type="button" class="primary-btn shrink-0" :disabled="attachmentFolderSaving || !attachmentFolderDraft.trim()" @click="emit('save-attachment-folder', attachmentFolderDraft)">
            <Save :size="12" />{{ attachmentFolderSaving ? "保存中" : "保存" }}
          </button>
        </div>
        <p v-if="attachmentFolderStatus" class="mt-1.5 text-[11px]" :class="attachmentFolderStatus === '已保存' ? 'text-success' : 'text-danger'">{{ attachmentFolderStatus }}</p>
      </div>
    </div>
  </section>

  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">文件</p>
    <div class="setting-row">
      <div>
        <p class="text-[12px] font-medium">永久删除（不经过回收站）</p>
        <p class="mt-0.5 text-[11px] text-ink-3">开启后删除无法恢复</p>
      </div>
      <button type="button" role="switch" :aria-checked="permanentDelete" class="toggle-switch" :class="{ 'is-on': permanentDelete }" :aria-label="permanentDelete ? '关闭永久删除' : '开启永久删除'" @click="emit('update-permanent-delete', !permanentDelete)"></button>
    </div>
    <div class="setting-row">
      <div>
        <p class="text-[12px] font-medium">改名时更新引用链接</p>
        <p class="mt-0.5 text-[11px] text-ink-3">关闭后，重命名笔记或文件夹不会改动其他笔记里的 [[双链]]</p>
      </div>
      <button type="button" role="switch" :aria-checked="updateLinksOnRename" class="toggle-switch" :class="{ 'is-on': updateLinksOnRename }" :aria-label="updateLinksOnRename ? '关闭改名时更新引用链接' : '开启改名时更新引用链接'" @click="emit('update-links-on-rename', !updateLinksOnRename)"></button>
    </div>
  </section>

  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">数据</p>
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">卡片数据</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3" :title="dataLocations.cardsDir ?? undefined">
          <FolderTree :size="12" class="shrink-0" />{{ dataLocations.cardsDir ?? cardsDirLabel }}
        </p>
      </div>
      <button v-if="dataLocations.cardsDir" type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('reveal-data-folder', 'cards')">打开…</button>
    </div>
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">应用配置</p>
        <p class="mt-0.5 text-[11px] text-ink-3">供应商、加密凭据与全局设置所在目录</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3" :title="dataLocations.configDir">
          <Database :size="12" class="shrink-0" />{{ dataLocations.configDir || "—" }}
        </p>
      </div>
      <button v-if="dataLocations.configDir" type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('reveal-data-folder', 'config')">打开…</button>
    </div>
  </section>

  <section class="mt-6">
    <p class="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">复习</p>
    <div class="setting-row">
      <div>
        <p class="text-[12px] font-medium">使用问答时启用AI评分</p>
        <p class="mt-0.5 text-[11px] text-ink-3">关闭时问答卡自行对照答案评分</p>
      </div>
      <button type="button" role="switch" :aria-checked="aiGradingEnabled" class="toggle-switch" :class="{ 'is-on': aiGradingEnabled }" :aria-label="aiGradingEnabled ? '关闭 AI 评分' : '开启 AI 评分'" @click="emit('update-ai-grading', !aiGradingEnabled)"></button>
    </div>
    <div class="setting-row items-start">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">每日复习上限</p>
        <p class="mt-0.5 text-[11px] text-ink-3">防止待复习卡片雪崩式堆积；设为 0 表示不限制，复习中心也可单次突破</p>
        <div class="mt-2.5 flex flex-wrap items-end gap-3">
          <label class="block">
            <span class="mb-1 block text-[11px] text-ink-3">每日新卡上限</span>
            <input v-model.number="dailyNewDraft" type="number" min="0" max="9999" class="field-input w-28 text-[12px]" aria-label="每日新卡上限" @keydown.enter="saveLimits" />
          </label>
          <label class="block">
            <span class="mb-1 block text-[11px] text-ink-3">每日总复习上限</span>
            <input v-model.number="dailyReviewDraft" type="number" min="0" max="9999" class="field-input w-28 text-[12px]" aria-label="每日总复习上限" @keydown.enter="saveLimits" />
          </label>
          <button type="button" class="primary-btn shrink-0" :disabled="!limitsDirty" @click="saveLimits">
            <Save :size="12" />保存
          </button>
        </div>
      </div>
    </div>

    <div class="setting-row items-start">
      <div class="min-w-0 flex-1 space-y-3">
        <div>
          <p class="text-[12px] font-medium">语音模拟面试（口述作答 / 读题）</p>
          <p class="mt-0.5 text-[11px] text-ink-3">支持中英术语混说识别；语音供应商独立于当前 AI 判分模型，互不影响</p>
        </div>
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label class="block">
            <span class="mb-1 block text-[11px] text-ink-3">语音识别引擎</span>
            <select
              :value="voiceSettings.asrEngine"
              class="field-input h-8 text-[12px]"
              aria-label="语音识别引擎"
              @change="updateVoice({ asrEngine: ($event.target as HTMLSelectElement).value as AsrEngineId })"
            >
              <option value="deepseek">DeepSeek 在线识别（推荐）</option>
              <option value="local_whisper">本地 Whisper（离线）</option>
            </select>
          </label>
          <label v-if="voiceSettings.asrEngine === 'deepseek'" class="block">
            <span class="mb-1 block text-[11px] text-ink-3">语音识别供应商</span>
            <select
              :value="voiceSettings.asrProviderId ?? ''"
              class="field-input h-8 text-[12px]"
              aria-label="语音识别供应商"
              @change="updateVoice({ asrProviderId: ($event.target as HTMLSelectElement).value || null })"
            >
              <option value="">自动匹配 DeepSeek 供应商</option>
              <option v-for="p in apiKeyProviders" :key="p.id" :value="p.id">{{ p.name }}（{{ p.id }}）</option>
            </select>
          </label>
        </div>
        <div class="flex items-center justify-between gap-3 pt-1">
          <div>
            <p class="text-[12px] font-medium">口述转写完成后自动提交判定</p>
            <p class="mt-0.5 text-[11px] text-ink-3">关闭时识别结果落入输入框，方便微调后再提交</p>
          </div>
          <button
            type="button"
            role="switch"
            :aria-checked="voiceSettings.autoSubmitAfterVoice"
            class="toggle-switch"
            :class="{ 'is-on': voiceSettings.autoSubmitAfterVoice }"
            aria-label="切换口述后自动提交判定"
            @click="updateVoice({ autoSubmitAfterVoice: !voiceSettings.autoSubmitAfterVoice })"
          ></button>
        </div>
        <div class="flex items-center justify-between gap-3">
          <div>
            <p class="text-[12px] font-medium">启用面试官语音读题（DeepSeek TTS）</p>
            <p class="mt-0.5 text-[11px] text-ink-3">开启后在 AI 问答卡片顶部显示读题按钮，自动过滤 Markdown 符号</p>
          </div>
          <button
            type="button"
            role="switch"
            :aria-checked="voiceSettings.ttsEnabled"
            class="toggle-switch"
            :class="{ 'is-on': voiceSettings.ttsEnabled }"
            aria-label="切换面试官语音读题"
            @click="updateVoice({ ttsEnabled: !voiceSettings.ttsEnabled })"
          ></button>
        </div>
      </div>
    </div>
  </section>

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
</template>
