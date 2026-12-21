<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import type { ReviewCard } from "../../domain/types";
import CardMarkdown from "./CardMarkdown.vue";
import RatingRow from "./RatingRow.vue";

/**
 * 自评问答卡：先回想再揭示参考答案，随后自评。
 * 本地揭示状态随卡片 :key 重建自动重置。
 */
const props = defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  rate: [rating: "again" | "hard" | "good"];
}>();

const revealed = ref(false);

/** 显示参考答案。 */
function reveal(): void {
  revealed.value = true;
}

/** 自评卡键盘：空格揭示答案，1/2/3 自评。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || props.busy) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (event.key === " ") {
    event.preventDefault();
    if (!revealed.value) {
      reveal();
    }
    return;
  }
  if (["1", "2", "3"].includes(event.key) && revealed.value) {
    emit("rate", event.key === "1" ? "again" : event.key === "2" ? "hard" : "good");
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <div class="text-center">
    <p class="card-kind text-[11px] tracking-wide text-ink-3 uppercase">问答</p>
    <div class="mt-3">
      <CardMarkdown :text="card.front" align="center" size="title" />
    </div>
  </div>
  <div v-if="revealed" class="mt-8 rounded-lg bg-bg-side p-5">
    <p class="text-[10px] font-medium tracking-wide text-accent-strong">参考答案</p>
    <div class="mt-2 font-serif text-ink">
      <CardMarkdown :text="card.back" />
    </div>
    <p v-if="card.detail" class="mt-3 border-t border-hairline/70 pt-2 text-[11px] text-ink-3">{{ card.detail }}</p>
  </div>
  <div v-else class="mt-8 flex justify-center">
    <button type="button" class="primary-btn !h-10 !px-6" @click="reveal">显示答案 <kbd class="kbd ml-1 !border-transparent !bg-white/20 !text-white">空格</kbd></button>
  </div>

  <RatingRow v-if="revealed" :busy="busy" @rate="emit('rate', $event)" />
</template>
