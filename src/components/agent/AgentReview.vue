<script setup lang="ts">
import { computed, proxyRefs, watch } from "vue";
import type { ReviewSessionFlow } from "../../services/reviewSession";
import ReviewCardHost from "../review/ReviewCardHost.vue";
const props = defineProps<{ flow: ReviewSessionFlow; aiGrading: boolean; studyEnabled?: boolean; studyBusy?: boolean; studyLabel?: string }>();
const emit = defineEmits<{ summary: [text: string]; generate: []; study: [] }>();
const state = computed(() => proxyRefs(props.flow));
const modes = { today: "今日到期", due: "今日到期", notes: "指定资料", cards: "指定卡片", weak: "薄弱卡", wrong: "错题", new: "新卡", random: "随机", cram: "突击" };
/** 挂载只加载真实复习队列，评分必须由卡片内用户动作触发。 */
watch(() => props.flow, flow => { void flow.loadQueue(true); }, { immediate: true });
/** 汇总以本轮已提交的统计为准，用户点击后才交给 Agent 继续讲解。 */
function discuss(): void {
  const { stats, outcomes } = state.value;
  const weak = outcomes.filter(item => item.rating !== "good").map(item => `${item.question}（${item.notePath}，${item.rating === 'again' ? '忘记' : '困难'}）${item.answer ? `，我的回答：${item.answer}` : ''}`).join("\n");
  emit("summary", `本轮${props.flow.practiceOnly ? "练习" : "正式复习"}完成：记得 ${stats.good} 张、困难 ${stats.hard} 张、忘记 ${stats.again} 张。请带我回顾薄弱点，一次讲解一个考点。\n${weak || '本轮都记得，可用一个迁移问题检查我的理解。'}`);
}
</script>
<template>
  <section class="my-4 rounded-xl border border-hairline bg-bg-paper p-5" :aria-label="flow.practiceOnly ? '对话内练习' : '对话内正式复习'">
    <header class="mb-5 flex justify-between text-[12px] text-ink-3"><span>{{ modes[flow.mode ?? "today"] }} · {{ flow.practiceOnly ? '仅练习 · 不改排期，仅本次打开期间保留进度' : '正式复习 · 计入学习进度' }}</span><span>{{ state.finished ? state.queue.length : Math.min(state.index + 1, state.queue.length) }} / {{ state.queue.length }}</span></header>
    <p v-if="state.loading" class="text-[13px]">正在读取复习卡…</p>
    <div v-else-if="state.finished" class="space-y-3 text-center">
      <p class="text-[16px] font-medium">本轮复习完成</p>
      <p class="text-[13px] text-ink-2">记得 {{ state.stats.good }} · 困难 {{ state.stats.hard }} · 忘记 {{ state.stats.again }}</p>
      <div class="flex flex-wrap justify-center gap-2">
        <button class="primary-btn" @click="discuss">和 Agent 回顾薄弱点</button>
        <button v-if="studyEnabled && !flow.practiceOnly" class="ghost-btn border border-hairline" :disabled="studyBusy || state.busy" @click="emit('study')">{{ studyLabel || '生成学习笔记' }}</button>
      </div>
    </div>
    <div v-else-if="!state.queue.length" class="space-y-3 text-[13px]">
      <p>{{ state.errorMessage || '当前范围没有可复习的卡片。可以先学习笔记，或生成学习卡片。' }}</p>
      <button class="ghost-btn" @click="emit('generate')">让 Agent 帮我生成卡片</button>
    </div>
    <ReviewCardHost v-else-if="state.currentCard" :card="state.currentCard" :busy="state.busy" :ai-grading="aiGrading" :evaluate="state.evaluate"
      :override-rating="state.overrideLastRating" @rate="state.rate" @next="state.nextCard" @error="state.errorMessage = $event" />
    <p v-if="state.errorMessage && state.queue.length" role="alert" class="mt-3 text-[12px] text-danger">{{ state.errorMessage }}</p>
  </section>
</template>
