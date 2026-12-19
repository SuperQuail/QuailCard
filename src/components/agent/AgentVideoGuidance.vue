<script setup lang="ts">
import ConfirmDialog from "../ConfirmDialog.vue";
import type { VideoGuidance } from "../../domain/videoGuidance";

/** 引导内容由 domain 层按公开错误码给出；为 null 时什么都不渲染。 */
defineProps<{ guidance: VideoGuidance | null }>();
/** confirm 交给上层跳转登录或设置，dismiss 只关闭本次提示。 */
const emit = defineEmits<{ dismiss: []; confirm: [] }>();
</script>

<template>
  <ConfirmDialog
    v-if="guidance"
    :open="true"
    :title="guidance.title"
    :body="guidance.body"
    :confirm-label="guidance.confirmLabel"
    cancel-label="稍后再说"
    @confirm="emit('confirm')"
    @cancel="emit('dismiss')"
  />
</template>
