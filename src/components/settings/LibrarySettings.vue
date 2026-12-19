<script setup lang="ts">
import { Database, FolderOpen, FolderTree, Save } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { DataLocations, VaultStatus } from "../../domain/types";
import { isAndroid } from "../../services/platform";
import SettingsSection from "./SettingsSection.vue";
import VaultArchiveSettings from "./VaultArchiveSettings.vue";
import VaultSecuritySettings from "./VaultSecuritySettings.vue";

/** 笔记库设置：Vault 位置、文件行为、数据目录与密码保护，只管这一份笔记库本身。 */
const props = defineProps<{
  vaultPath: string;
  vaultStatus: VaultStatus | null;
  /** 删除笔记时是否跳过系统回收站（全局设置）。 */
  permanentDelete: boolean;
  /** 改名/移动笔记时是否自动改写其他笔记里的双链（全局设置）。 */
  updateLinksOnRename: boolean;
  attachmentFolder: string;
  attachmentFolderSaving: boolean;
  attachmentFolderStatus: string;
  dataLocations: DataLocations;
  /** Android 归档导入/导出进行中，禁用入口避免并发。 */
  vaultArchiveBusy?: boolean;
}>();

const emit = defineEmits<{
  "change-vault": [];
  "update-permanent-delete": [enabled: boolean];
  "update-links-on-rename": [enabled: boolean];
  "save-attachment-folder": [attachmentFolder: string];
  "reveal-data-folder": [target: "cards" | "config"];
  "set-vault-password": [password: string, done: (error?: string) => void];
  "import-vault-archive": [];
  "export-vault-archive": [];
}>();

const attachmentFolderDraft = ref(props.attachmentFolder);

/** Vault 配置变化时替换草稿，避免跨 Vault 串值。 */
watch(() => props.attachmentFolder, (value) => {
  attachmentFolderDraft.value = value;
});

/** 切换永久删除：Android 没有回收站，始终永久删除，不发送切换事件。 */
function togglePermanentDelete(): void {
  if (isAndroid.value) {
    return;
  }
  emit("update-permanent-delete", !props.permanentDelete);
}

/** 卡片数据目录的短展示名（vault 名 + .quailcard）。 */
const cardsDirLabel = computed(() => {
  const name = props.vaultPath.split(/[\\/]/).filter(Boolean).pop() ?? "";
  return name ? `${name}/.quailcard` : "未打开 Vault";
});
</script>

<template>
  <h2 class="text-[16px] font-semibold">笔记库</h2>

  <SettingsSection title="Vault">
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">{{ isAndroid ? "应用专属 Vault" : "Vault 文件夹" }}</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3">
          <FolderOpen :size="12" class="shrink-0" />{{ isAndroid ? (vaultPath ? "仅使用应用专属存储" : "未选择") : (vaultPath || "未选择") }}
        </p>
      </div>
      <button v-if="!isAndroid" type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('change-vault')">更换…</button>
    </div>
    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <label for="attachment-folder" class="text-[12px] font-medium">图片附件文件夹</label>
        <div class="mt-2 flex items-center gap-2">
          <input id="attachment-folder" v-model="attachmentFolderDraft" class="field-input" placeholder="attachments" @keydown.enter="emit('save-attachment-folder', attachmentFolderDraft)" />
          <button type="button" class="primary-btn shrink-0" :disabled="attachmentFolderSaving || !attachmentFolderDraft.trim()" @click="emit('save-attachment-folder', attachmentFolderDraft)">
            <Save :size="12" />{{ attachmentFolderSaving ? "保存中" : "保存" }}
          </button>
        </div>
        <p v-if="attachmentFolderStatus" class="mt-1.5 text-[11px]" :class="attachmentFolderStatus === '已保存' ? 'text-success' : 'text-danger'">{{ attachmentFolderStatus }}</p>
      </div>
    </div>
  </SettingsSection>

  <VaultArchiveSettings
    v-if="isAndroid"
    :busy="vaultArchiveBusy"
    @import-vault-archive="emit('import-vault-archive')"
    @export-vault-archive="emit('export-vault-archive')"
  />

  <SettingsSection title="文件行为">
    <div class="setting-row">
      <div>
        <p class="text-[12px] font-medium">改名时更新引用链接</p>
      </div>
      <button type="button" role="switch" :aria-checked="updateLinksOnRename" class="toggle-switch" :class="{ 'is-on': updateLinksOnRename }" :aria-label="updateLinksOnRename ? '关闭改名时更新引用链接' : '开启改名时更新引用链接'" @click="emit('update-links-on-rename', !updateLinksOnRename)"></button>
    </div>
    <div class="setting-row">
      <div>
        <p class="text-[12px] font-medium">永久删除</p>
        <p v-if="isAndroid" class="mt-0.5 text-[11px] text-ink-3">
          Android 没有系统回收站，删除将始终为永久删除，无法恢复。
        </p>
      </div>
      <button
        type="button"
        role="switch"
        :aria-checked="isAndroid || permanentDelete"
        class="toggle-switch"
        :class="{ 'is-on': isAndroid || permanentDelete }"
        :disabled="isAndroid"
        :aria-label="isAndroid ? 'Android 没有系统回收站，删除一律永久生效' : permanentDelete ? '关闭永久删除' : '开启永久删除'"
        :title="isAndroid ? 'Android 没有系统回收站，删除一律永久生效' : undefined"
        @click="togglePermanentDelete"
      ></button>
    </div>
  </SettingsSection>

  <SettingsSection title="存储位置">
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">卡片数据</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3" :title="isAndroid ? undefined : (dataLocations.cardsDir ?? undefined)">
          <FolderTree :size="12" class="shrink-0" />{{ isAndroid ? "应用专属存储" : (dataLocations.cardsDir ?? cardsDirLabel) }}
        </p>
      </div>
      <button v-if="!isAndroid && dataLocations.cardsDir" type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('reveal-data-folder', 'cards')">打开…</button>
    </div>
    <div class="setting-row">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">应用配置</p>
        <p class="mt-0.5 flex items-center gap-1.5 truncate text-[11px] text-ink-3" :title="isAndroid ? undefined : dataLocations.configDir">
          <Database :size="12" class="shrink-0" />{{ isAndroid ? "应用专属存储（不随 ZIP 导出）" : (dataLocations.configDir || "—") }}
        </p>
      </div>
      <button v-if="!isAndroid && dataLocations.configDir" type="button" class="ghost-btn shrink-0 border border-hairline" @click="emit('reveal-data-folder', 'config')">打开…</button>
    </div>
  </SettingsSection>

  <VaultSecuritySettings
    :vault-status="vaultStatus"
    @set-vault-password="(password, done) => emit('set-vault-password', password, done)"
  />
</template>
