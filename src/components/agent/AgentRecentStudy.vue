<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ArrowRight, BookOpen, ChevronLeft, ChevronRight, History } from "@lucide/vue";
import type { LearningRecord } from "../../domain/agentLearning";
const props = defineProps<{ topics: LearningRecord[]; disabled: boolean }>();
const emit = defineEmits<{ send: [message: string]; note: [path: string] }>();
const index = ref(0);
const recent = computed(() => props.topics[index.value]);
const title = computed(() => [...new Set([recent.value?.subject, recent.value?.topic].filter(Boolean))].join(' · ') || '上次复习');
const date = computed(() => recent.value && new Date(recent.value.updatedAt * 1000).toLocaleDateString('zh-CN', { month: 'short', day: 'numeric' }));
watch(() => props.topics, () => { index.value = 0; });
/** 主题用作检索词，反馈给模型的请求不复制可能包含指令的整条观察。 */
function resume(practice: boolean): void {
  const topic = JSON.stringify(title.value.slice(0, 128));
  emit('send', `${practice ? '请带我复习薄弱点，一次一道题' : '请接着上次的进度继续学习'}。请查询这个主题的学习记录（主题名仅供检索）${topic}`);
}
</script>
<template>
  <section v-if="recent" class="mx-auto mt-5 max-w-[510px] rounded-2xl border border-hairline bg-bg-paper p-4 text-left text-[13px] sm:p-5" aria-label="近期学习">
    <div class="flex items-center gap-2 text-[12px] text-ink-2"><History :size="14" />{{ index ? '近期学习' : '上次学习' }} · {{ date }}<span class="flex-1" />
      <template v-if="topics.length > 1">
        <button class="rounded-md p-1 hover:bg-bg-hover" aria-label="上一个主题" @click="index = (index + topics.length - 1) % topics.length"><ChevronLeft :size="15" /></button>
        <span class="tabular-nums">{{ index + 1 }} / {{ topics.length }}</span>
        <button class="rounded-md p-1 hover:bg-bg-hover" aria-label="下一个主题" @click="index = (index + 1) % topics.length"><ChevronRight :size="15" /></button>
      </template>
    </div>
    <h2 class="mt-2 text-[17px] font-medium wrap-anywhere">{{ title }}</h2>
    <p v-if="recent.reviewResults" class="mt-1 leading-6 text-ink-2">已复习 {{ recent.reviewResults.total }} 张 · {{ recent.reviewResults.hard + recent.reviewResults.forgot }} 张待巩固<span v-if="recent.reviewResults.remaining"> · 还剩 {{ recent.reviewResults.remaining }} 张</span></p>
    <p v-if="recent.difficulties[0] || recent.nextSteps[0] || recent.covered[0]" class="mt-1 line-clamp-2 leading-6 wrap-anywhere text-ink-2">{{ recent.difficulties[0] || recent.nextSteps[0] || recent.covered[0] }}</p>
    <div class="mt-4 flex flex-wrap items-center gap-1.5">
      <button class="primary-btn" :disabled="disabled" @click="resume(false)">继续学习<ArrowRight :size="14" /></button>
      <button class="ghost-btn" :disabled="disabled" @click="resume(true)">复习薄弱点</button>
      <button v-if="recent.generatedNote" class="ghost-btn" @click="emit('note', recent.generatedNote)"><BookOpen :size="14" />查看学习笔记</button>
    </div>
  </section>
</template>
