<script setup lang="ts">
import { Clock3, Download, Plus, Upload } from "@lucide/vue";

/** Android 启动页：只用应用专属 Vault，不提供路径输入、浏览或最近列表。 */
const props = withDefaults(defineProps<{
  hasVault: boolean;
  opening?: boolean;
  error?: string;
}>(), { opening: false, error: "" });

const emit = defineEmits<{
  "open-vault": [];
  "create-vault": [];
  "import-vault": [];
}>();

/** 忙碌时所有入口都禁用，避免并发打开/导入。 */
function disabled(): boolean {
  return props.opening;
}
</script>

<template>
  <div class="app-safe-page flex min-h-screen items-center justify-center bg-bg px-6">
    <div class="flex w-full max-w-[400px] flex-col items-center text-center">
      <span class="grid size-12 place-items-center rounded-xl bg-accent text-[20px] font-bold text-white">Q</span>
      <h1 class="mt-5 text-[22px] font-semibold tracking-tight">QuailCard</h1>
      <p class="mt-2 text-[11px] leading-5 text-ink-3">
        Android 仅使用本应用的专属存储作为 Vault，不访问公共存储，也不支持选择任意文件夹。
      </p>

      <template v-if="hasVault">
        <p class="mt-6 text-[11px] text-ink-3">已找到应用内的知识库</p>
        <button type="button" class="primary-btn mt-2 w-full !h-10" :disabled="disabled()" @click="emit('open-vault')">
          <Clock3 v-if="opening" :size="14" />{{ opening ? "正在打开…" : "打开我的知识库" }}
        </button>
        <button type="button" class="ghost-btn mt-2 w-full justify-center border border-hairline" :disabled="disabled()" @click="emit('import-vault')">
          <Upload :size="14" />从 ZIP 导入（替换现有 Vault）…
        </button>
      </template>

      <template v-else>
        <button type="button" class="primary-btn mt-6 w-full !h-10" :disabled="disabled()" @click="emit('import-vault')">
          <Download :size="14" />{{ opening ? "正在处理…" : "从 ZIP 导入 Vault…" }}
        </button>
        <button type="button" class="ghost-btn mt-2 w-full justify-center border border-hairline" :disabled="disabled()" @click="emit('create-vault')">
          <Plus :size="14" />新建空白 Vault
        </button>
      </template>

      <p v-if="error" class="mt-4 text-[11px] text-danger">{{ error }}</p>
    </div>
  </div>
</template>
