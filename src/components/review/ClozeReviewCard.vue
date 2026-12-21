<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { parseClozeSegments } from "../../domain/cloze";
import type { ReviewCard } from "../../domain/types";
import CardMarkdown from "./CardMarkdown.vue";
import RatingRow from "./RatingRow.vue";

/**
 * 填空卡（Cloze）：支持单空点击揭晓与空格一键显示全部答案，全部揭晓后自评。
 * 本地揭晓集合随外层 :key 重建自动重置。
 */
const props = defineProps<{
  card: ReviewCard;
  busy: boolean;
  suspended?: boolean;
}>();

const emit = defineEmits<{
  rate: [rating: "again" | "hard" | "good"];
}>();

const segments = computed(() => parseClozeSegments(props.card.front));
const blankIds = computed(() => segments.value.filter((seg) => seg.kind === "blank").map((seg) => seg.id));
const revealedIds = ref<Set<string>>(new Set());

/** 所有填空均已揭晓（或异常无空）时进入自评阶段。 */
const allRevealed = computed(() => blankIds.value.length === 0 || blankIds.value.every((id) => revealedIds.value.has(id)));

/** 单独揭晓某一个填空。 */
function revealBlank(id: string): void {
  if (revealedIds.value.has(id)) return;
  const next = new Set(revealedIds.value);
  next.add(id);
  revealedIds.value = next;
}

/** 一次性揭晓全部填空。 */
function revealAll(): void {
  revealedIds.value = new Set(blankIds.value);
}

/** 填空卡键盘：空格揭晓全部答案，全部揭晓后按 1/2/3 自评。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.suspended || props.busy) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (event.key === " ") {
    event.preventDefault();
    if (!allRevealed.value) {
      revealAll();
    }
    return;
  }
  if (["1", "2", "3"].includes(event.key) && allRevealed.value) {
    emit("rate", event.key === "1" ? "again" : event.key === "2" ? "hard" : "good");
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <div class="text-center">
    <p class="card-kind text-[11px] tracking-wide text-ink-3 uppercase">填空</p>
    <div class="mt-4 rounded-xl bg-bg-side/70 px-6 py-5 text-left font-serif text-[16px] leading-8 whitespace-pre-wrap text-ink [overflow-wrap:anywhere]">
      <template v-for="(seg, idx) in segments" :key="seg.kind === 'blank' ? seg.id : `text-${idx}`">
        <span v-if="seg.kind === 'text'">{{ seg.text }}</span>
        <button
          v-else
          type="button"
          class="mx-0.5 inline-flex items-baseline rounded px-2 py-0.5 font-sans text-[15px] transition"
          :class="revealedIds.has(seg.id)
            ? 'border-b-2 border-accent bg-accent/10 font-semibold text-accent-strong'
            : 'border-b-2 border-accent/60 bg-bg-paper text-accent-strong hover:bg-accent/15'"
          :aria-label="revealedIds.has(seg.id) ? `答案：${seg.answer}` : `揭晓填空${seg.hint ? `（提示：${seg.hint}）` : ''}`"
          @click="revealBlank(seg.id)"
        >
          {{ revealedIds.has(seg.id) ? seg.answer : (seg.hint ? `[${seg.hint}]` : "[ … ]") }}
        </button>
      </template>
    </div>
  </div>

  <div v-if="allRevealed && (card.back.trim() || card.detail.trim())" class="mt-6 rounded-lg bg-bg-side p-5">
    <p class="text-[10px] font-medium tracking-wide text-accent-strong">补充解析</p>
    <div v-if="card.back.trim()" class="mt-2 font-serif text-ink">
      <CardMarkdown :text="card.back" />
    </div>
    <p v-if="card.detail.trim()" class="mt-3 border-t border-hairline/70 pt-2 text-[11px] text-ink-3">{{ card.detail }}</p>
  </div>

  <div v-if="!allRevealed" class="mt-8 flex flex-col items-center gap-2">
    <button type="button" class="primary-btn !h-10 !px-6" @click="revealAll">
      显示全部答案 <kbd class="kbd ml-1 !border-transparent !bg-white/20 !text-white">空格</kbd>
    </button>
    <p class="text-[11px] text-ink-3">点击单个空格可逐项揭晓</p>
  </div>

  <RatingRow v-if="allRevealed" :busy="busy" @rate="emit('rate', $event)" />
</template>
