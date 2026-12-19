<script setup lang="ts">
import { Download, Upload } from "@lucide/vue";
import SettingsSection from "./SettingsSection.vue";

/** Android 专属的 Vault 备份/迁移入口，只上抛事件，不直接调用后端。 */
defineProps<{ busy?: boolean }>();

const emit = defineEmits<{
  "import-vault-archive": [];
  "export-vault-archive": [];
}>();
</script>

<template>
  <SettingsSection title="备份与迁移">
    <div class="setting-row setting-row--stack">
      <div class="min-w-0 flex-1">
        <p class="text-[12px] font-medium">Vault ZIP</p>
        <p class="mt-0.5 text-[11px] leading-5 text-ink-3">
          导出只包含 Vault 内容（笔记、附件、.quailcard 卡片与复习历史），不包含 API Key、供应商配置、vault.bin 或 settings.toml。
        </p>
        <p class="text-[11px] leading-5 text-ink-3">导入会替换应用内当前 Vault 的全部内容，无法恢复，请先导出备份。</p>
        <div class="mt-2 flex flex-wrap items-center gap-2">
          <button type="button" class="ghost-btn shrink-0 border border-hairline" :disabled="busy" @click="emit('import-vault-archive')">
            <Upload :size="12" />{{ busy ? "处理中…" : "导入 ZIP…" }}
          </button>
          <button type="button" class="ghost-btn shrink-0 border border-hairline" :disabled="busy" @click="emit('export-vault-archive')">
            <Download :size="12" />{{ busy ? "处理中…" : "导出 ZIP…" }}
          </button>
        </div>
      </div>
    </div>
  </SettingsSection>
</template>
