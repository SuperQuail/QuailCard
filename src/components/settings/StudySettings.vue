<script setup lang="ts">
import { Save } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { AsrEngineId, ProviderSummary, ReviewLimits, VoiceSettings } from "../../domain/types";
import { isAndroid } from "../../services/platform";
import SettingsSection from "./SettingsSection.vue";

/** 学习设置：复习判分、每日上限与语音模拟面试，不再混在笔记库设置里。 */
const props = withDefaults(defineProps<{
  aiGradingEnabled: boolean;
  /** 每日复习上限偏好（0 表示不限）。 */
  reviewLimits?: ReviewLimits;
  /** 语音口述与模拟面试设置。 */
  voiceSettings?: VoiceSettings;
  /** 已配置的模型供应商列表，供独立绑定语音识别供应商（不强绑定当前 AI 判分模型）。 */
  providers?: ProviderSummary[];
}>(), {
  reviewLimits: () => ({ dailyNewLimit: 25, dailyReviewLimit: 150 }),
  voiceSettings: () => ({ asrEngine: "deepseek", asrProviderId: null, autoSubmitAfterVoice: false, ttsEnabled: false }),
  providers: () => [],
});

const emit = defineEmits<{
  "update-ai-grading": [enabled: boolean];
  "save-review-limits": [limits: ReviewLimits];
  "save-voice-settings": [settings: VoiceSettings];
}>();

const dailyNewDraft = ref(props.reviewLimits.dailyNewLimit);
const dailyReviewDraft = ref(props.reviewLimits.dailyReviewLimit);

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
</script>

<template>
  <h2 class="text-[16px] font-semibold">学习</h2>

  <SettingsSection title="复习">
    <div class="setting-row">
      <p class="text-[12px] font-medium">问答卡 AI 评分</p>
      <button type="button" role="switch" :aria-checked="aiGradingEnabled" class="toggle-switch" :class="{ 'is-on': aiGradingEnabled }" :aria-label="aiGradingEnabled ? '关闭 AI 评分' : '开启 AI 评分'" @click="emit('update-ai-grading', !aiGradingEnabled)"></button>
    </div>
    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">每日复习上限</p>
        <div class="mt-2.5 flex flex-wrap items-end gap-3">
          <label class="block">
            <span class="mb-1 block text-[11px] text-ink-3">每日新卡上限</span>
            <input v-model.number="dailyNewDraft" type="number" min="0" max="9999" class="field-input setting-field setting-field-sm" aria-label="每日新卡上限" @keydown.enter="saveLimits" />
          </label>
          <label class="block">
            <span class="mb-1 block text-[11px] text-ink-3">每日总复习上限</span>
            <input v-model.number="dailyReviewDraft" type="number" min="0" max="9999" class="field-input setting-field setting-field-sm" aria-label="每日总复习上限" @keydown.enter="saveLimits" />
          </label>
          <button type="button" class="primary-btn shrink-0" :disabled="!limitsDirty" @click="saveLimits">
            <Save :size="12" />保存
          </button>
        </div>
      </div>
    </div>
  </SettingsSection>

  <SettingsSection title="语音模拟面试">
    <div class="setting-row">
      <p class="text-[12px] font-medium">语音识别引擎</p>
      <select
        :value="voiceSettings.asrEngine"
        class="field-input setting-field"
        aria-label="语音识别引擎"
        @change="updateVoice({ asrEngine: ($event.target as HTMLSelectElement).value as AsrEngineId })"
      >
        <option value="deepseek">DeepSeek 在线识别（推荐）</option>
        <option value="local_whisper" :disabled="isAndroid">{{ isAndroid ? "本地 Whisper（离线，Android 暂不支持）" : "本地 Whisper（离线）" }}</option>
      </select>
    </div>
    <div v-if="voiceSettings.asrEngine === 'deepseek'" class="setting-row">
      <p class="text-[12px] font-medium">语音识别供应商</p>
      <select
        :value="voiceSettings.asrProviderId ?? ''"
        class="field-input setting-field"
        aria-label="语音识别供应商"
        @change="updateVoice({ asrProviderId: ($event.target as HTMLSelectElement).value || null })"
      >
        <option value="">自动匹配 DeepSeek 供应商</option>
        <option v-for="p in apiKeyProviders" :key="p.id" :value="p.id">{{ p.name }}（{{ p.id }}）</option>
      </select>
    </div>
    <div class="setting-row">
      <p class="text-[12px] font-medium">口述转写完成后自动提交判定</p>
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
    <div class="setting-row">
      <p class="text-[12px] font-medium" title="启用面试官语音读题（DeepSeek TTS）">面试官语音读题</p>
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
  </SettingsSection>
</template>
