<script setup lang="ts">
import { ChevronLeft, Film } from "@lucide/vue";
import { onMounted, ref, watch } from "vue";
import { loadVideoToolState, videoState } from "../../services/stores/videoStore";
import BilibiliToolSettings from "./BilibiliToolSettings.vue";
import SettingsSection from "./SettingsSection.vue";

/**
 * 工具设置：列表页只做入口索引与登录态摘要，具体配置交给各工具自己的面板。
 */
const props = defineProps<{
  /** 外部指定要直达的工具；null 表示停留在工具列表。 */
  openTool?: "bilibili" | null;
}>();

/** 当前视图：list 为工具列表，bilibili 为视频转笔记的配置页。 */
const view = ref<"list" | "bilibili">("list");

/** 外部要求直达某个工具（如点击底栏视频入口）时，直接切到对应配置页。 */
watch(() => props.openTool, (tool) => {
  if (tool === "bilibili") {
    view.value = "bilibili";
  }
}, { immediate: true });

/** 进入工具列表即补读登录态；命中缓存后不会重复请求后端。 */
onMounted(() => { void loadVideoToolState(); });
</script>

<template>
  <SettingsSection v-if="view === 'list'" title="工具">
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
        <button type="button" class="ghost-btn border border-hairline" aria-label="配置视频转笔记" @click="view = 'bilibili'">配置</button>
      </div>
    </div>
  </SettingsSection>

  <div v-else class="mt-7">
    <div class="flex items-center gap-1.5">
      <button type="button" class="icon-btn" aria-label="返回工具" @click="view = 'list'">
        <ChevronLeft :size="16" />
      </button>
      <h2 class="text-[16px] font-semibold">视频转笔记</h2>
    </div>

    <BilibiliToolSettings />
  </div>
</template>
