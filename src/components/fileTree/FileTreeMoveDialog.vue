<script setup lang="ts">
import { computed } from "vue";
import { Folder, X } from "@lucide/vue";
import { canMoveInto, type NoteMoveItem } from "../../domain/notePaths";

/**
 * Android 触屏的「移动到…」目标选择弹窗：触摸没有拖拽，用户在这里选目标目录。
 * 只展示目录与可用性，真正生成移动计划与执行仍由 FileTree 与 App 的现有用例负责。
 */
const props = defineProps<{ items: NoteMoveItem[]; folders: string[] }>();
const emit = defineEmits<{ pick: [folder: string]; close: [] }>();

/** 顶层根目录 + 全部文件夹；当前原地不动或自身子树由 canMoveInto 禁用。 */
const options = computed(() => ["", ...props.folders]);

/** 弹窗标题只描述一个条目，多选沿用数量。 */
const itemLabel = computed(() => {
  if (props.items.length !== 1) return `${props.items.length} 项`;
  const path = props.items[0]?.path ?? "";
  return `「${path.slice(path.lastIndexOf("/") + 1)}」`;
});

/** 该目录至少能容纳一个待移动条目时才算可用，避免确认后产生空计划。 */
function allowed(folder: string): boolean {
  return props.items.some((item) => canMoveInto(item, folder));
}
</script>

<template>
  <Teleport to="body">
    <div class="overlay-backdrop flex items-start justify-center pt-20" @click.self="emit('close')">
      <div class="modal-panel w-full max-w-[420px] p-4" role="dialog" aria-modal="true" aria-label="移动到文件夹">
        <header class="mb-3 flex items-center justify-between">
          <h2 class="text-[13px] font-semibold">移动{{ itemLabel }}</h2>
          <button type="button" class="icon-btn" aria-label="关闭" @click="emit('close')"><X :size="15" /></button>
        </header>
        <p class="mb-2 text-[11px] text-ink-3">选择目标文件夹；不能移动到自身或其子目录。</p>
        <div class="soft-scrollbar max-h-[50vh] space-y-0.5 overflow-y-auto">
          <button
            v-for="folder in options"
            :key="folder"
            type="button"
            class="flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-[12px] text-ink-2 hover:bg-bg-hover disabled:cursor-not-allowed disabled:opacity-40"
            :disabled="!allowed(folder)"
            @click="emit('pick', folder)"
          >
            <Folder :size="13" class="shrink-0" />
            <span class="truncate">{{ folder || "根目录" }}</span>
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
