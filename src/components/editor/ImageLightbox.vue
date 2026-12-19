<script setup lang="ts">
import { RotateCcw, X, ZoomIn, ZoomOut } from "@lucide/vue";
import { onBeforeUnmount, onMounted, ref } from "vue";

/** 灯箱展示载荷：全部来自已验证的本地图片预览。 */
export interface ImageLightboxItem {
  dataUrl: string;
  alt: string;
  source: string;
}

/**
 * 图片灯箱查看器：放大查看笔记内本地图片细节，支持滚轮/按钮缩放与 Esc 关闭。
 *
 * 契约：只渲染已由后端鉴权解码的 dataUrl，不发起任何网络或磁盘访问。
 */
defineProps<{ image: ImageLightboxItem }>();

const emit = defineEmits<{ close: [] }>();

const scale = ref(1);
const MIN_SCALE = 0.5;
const MAX_SCALE = 4;

/** 步进缩放并钳制到合理倍率。 */
function adjustScale(delta: number): void {
  const next = Math.round((scale.value + delta) * 100) / 100;
  scale.value = Math.max(MIN_SCALE, Math.min(MAX_SCALE, next));
}

/** 滚轮缩放：以当前指针所在图片为中心调整缩放倍率。 */
function handleWheel(event: WheelEvent): void {
  event.preventDefault();
  adjustScale(event.deltaY < 0 ? 0.2 : -0.2);
}

/** 快捷键：Esc 关闭，+/- 缩放，0 复位 100%。 */
function handleKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  } else if (event.key === "+" || event.key === "=") {
    event.preventDefault();
    adjustScale(0.25);
  } else if (event.key === "-") {
    event.preventDefault();
    adjustScale(-0.25);
  } else if (event.key === "0") {
    event.preventDefault();
    scale.value = 1;
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      class="qc-safe-inset fixed inset-0 z-90 flex flex-col bg-black/75 backdrop-blur-xs"
      role="dialog"
      aria-modal="true"
      aria-label="查看图片"
      @click.self="emit('close')"
      @wheel="handleWheel"
    >
      <header class="flex h-11 shrink-0 items-center justify-between px-4 text-[12px] text-white/85">
        <span class="min-w-0 truncate">{{ image.alt || image.source }}</span>
        <div class="flex shrink-0 items-center gap-1">
          <button type="button" class="rounded-md p-1.5 hover:bg-white/15" title="缩小 (-)" aria-label="缩小" @click="adjustScale(-0.25)">
            <ZoomOut :size="15" />
          </button>
          <span class="w-12 text-center font-mono text-[11px]">{{ Math.round(scale * 100) }}%</span>
          <button type="button" class="rounded-md p-1.5 hover:bg-white/15" title="放大 (+)" aria-label="放大" @click="adjustScale(0.25)">
            <ZoomIn :size="15" />
          </button>
          <button type="button" class="rounded-md p-1.5 hover:bg-white/15" title="重置 (0)" aria-label="重置缩放" @click="scale = 1">
            <RotateCcw :size="14" />
          </button>
          <button type="button" class="ml-1 rounded-md p-1.5 hover:bg-white/15" title="关闭 (Esc)" aria-label="关闭" @click="emit('close')">
            <X :size="16" />
          </button>
        </div>
      </header>
      <div class="flex min-h-0 flex-1 items-center justify-center overflow-auto p-6" @click.self="emit('close')">
        <img
          :src="image.dataUrl"
          :alt="image.alt"
          class="max-h-full max-w-full rounded-md object-contain shadow-2xl transition-transform duration-100"
          :style="{ transform: `scale(${scale})` }"
        />
      </div>
    </div>
  </Teleport>
</template>
