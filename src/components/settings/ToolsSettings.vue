<script setup lang="ts">
import { Film } from "@lucide/vue";
import { onMounted } from "vue";
import { loadVideoToolState, videoState } from "../../services/stores/videoStore";
import SettingsSection from "./SettingsSection.vue";

/**
 * Agent 页里的工具入口：只列工具和登录态摘要，具体配置由设置覆盖层打开独立子页。
 * 契约：这里不承载配置表单，点击配置只上抛工具标识。
 */
const emit = defineEmits<{ "open-tool": [toolId: "bilibili"] }>();

/** 进入工具入口即补读登录态；命中缓存后不会重复请求后端。 */
onMounted(() => { void loadVideoToolState(); });
</script>

<template>
  <SettingsSection title="工具">
    <div class="setting-row">
      <div class="flex min-w-0 items-center gap-2.5">
        <Film :size="16" :stroke-width="1.8" class="shrink-0 text-ink-2" />
        <span class="min-w-0 truncate text-[12px] font-medium">视频转笔记</span>
      </div>
      <div class="flex shrink-0 items-center gap-3">
        <span class="flex items-center gap-1.5 text-[11px]" :class="videoState.login?.loggedIn ? 'text-success' : 'text-ink-3'">
          <span class="size-1.5 shrink-0 rounded-full" :class="videoState.login?.loggedIn ? 'bg-success' : 'bg-hairline'" />
          {{ videoState.login?.loggedIn ? "已登录" : "未登录" }}
        </span>
        <button type="button" class="ghost-btn border border-hairline" aria-label="配置视频转笔记" @click="emit('open-tool', 'bilibili')">配置</button>
      </div>
    </div>
  </SettingsSection>
</template>
