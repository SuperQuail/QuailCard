<script setup lang="ts">
import type { ReviewRating } from "../../domain/types";

/** 自评分数行：忘记/困难/记得，支持高亮 AI 推荐档位。 */
defineProps<{
  busy: boolean;
  recommended?: ReviewRating;
}>();

const emit = defineEmits<{
  rate: [rating: ReviewRating];
}>();

const options: Array<{ rating: ReviewRating; label: string; key: string; hoverClass: string; activeClass: string }> = [
  { rating: "again", label: "忘记", key: "1", hoverClass: "hover:border-danger hover:text-danger", activeClass: "border-danger bg-danger/8 text-danger" },
  { rating: "hard", label: "困难", key: "2", hoverClass: "hover:border-warning hover:text-warning", activeClass: "border-warning bg-warning/8 text-warning" },
  { rating: "good", label: "记得", key: "3", hoverClass: "hover:border-success hover:text-success", activeClass: "border-success bg-success/8 text-success" },
];
</script>

<template>
  <div class="mt-6 grid grid-cols-3 gap-2">
    <button
      v-for="item in options"
      :key="item.rating"
      type="button"
      class="relative flex h-11 items-center justify-center gap-2 rounded-lg border text-[13px] font-medium transition"
      :class="recommended === item.rating ? item.activeClass : ['border-hairline bg-bg-paper', item.hoverClass]"
      :disabled="busy"
      @click="emit('rate', item.rating)"
    >
      <span>{{ item.label }}</span>
      <kbd class="kbd">{{ item.key }}</kbd>
      <span
        v-if="recommended === item.rating"
        class="absolute -top-2 right-2 rounded-full bg-bg-paper px-1.5 text-[9px] font-semibold leading-4 shadow-xs ring-1 ring-current/25"
      >推荐</span>
    </button>
  </div>
</template>
