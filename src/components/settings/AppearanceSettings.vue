<script setup lang="ts">
import type { EditorFontFamilyId, EditorLineWidthId, FontSizeId, ThemeId } from "../../domain/types";
import SettingSegmented from "./SettingSegmented.vue";
import SettingsSection from "./SettingsSection.vue";

withDefaults(defineProps<{
  theme: ThemeId;
  fontSize: FontSizeId;
  editorLineWidth?: EditorLineWidthId;
  editorFontFamily?: EditorFontFamilyId;
}>(), {
  editorLineWidth: "comfortable",
  editorFontFamily: "serif",
});

const emit = defineEmits<{
  "update-theme": [theme: ThemeId];
  "update-font-size": [size: FontSizeId];
  "update-editor-line-width": [width: EditorLineWidthId];
  "update-editor-font-family": [family: EditorFontFamilyId];
}>();

/* 选项都是少量固定值，用分段选择而不是下拉框：一眼看全、点一下生效。 */
const themeOptions: Array<{ id: string; label: string }> = [
  { id: "light", label: "浅色" },
  { id: "dark", label: "深色" },
];

const fontSizeOptions: Array<{ id: string; label: string }> = [
  { id: "compact", label: "紧凑" },
  { id: "standard", label: "标准" },
  { id: "comfortable", label: "舒适" },
  { id: "large", label: "大" },
];

const lineWidthOptions: Array<{ id: string; label: string }> = [
  { id: "comfortable", label: "护眼窄栏" },
  { id: "wide", label: "宽屏自适应" },
];

const fontFamilyOptions: Array<{ id: string; label: string }> = [
  { id: "serif", label: "衬线体" },
  { id: "sans", label: "无衬线" },
];
</script>

<template>
  <h2 class="text-[16px] font-semibold">外观</h2>

  <SettingsSection title="主题">
    <div class="setting-row">
      <p class="text-[12px] font-medium">界面主题</p>
      <SettingSegmented name="theme" label="界面主题" :model-value="theme" :options="themeOptions" @update:model-value="emit('update-theme', $event as ThemeId)" />
    </div>
  </SettingsSection>

  <SettingsSection title="正文排版">
    <div class="setting-row">
      <p class="text-[12px] font-medium">正文字号</p>
      <SettingSegmented name="font-size" label="正文字号" :model-value="fontSize" :options="fontSizeOptions" @update:model-value="emit('update-font-size', $event as FontSizeId)" />
    </div>
    <div class="setting-row">
      <p class="text-[12px] font-medium">阅读行宽</p>
      <SettingSegmented name="line-width" label="阅读行宽" :model-value="editorLineWidth" :options="lineWidthOptions" @update:model-value="emit('update-editor-line-width', $event as EditorLineWidthId)" />
    </div>
    <div class="setting-row">
      <p class="text-[12px] font-medium">正文字体</p>
      <SettingSegmented name="font-family" label="正文字体" :model-value="editorFontFamily" :options="fontFamilyOptions" @update:model-value="emit('update-editor-font-family', $event as EditorFontFamilyId)" />
    </div>
  </SettingsSection>
</template>
