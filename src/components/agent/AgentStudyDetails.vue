<script setup lang="ts">
import { computed, ref } from "vue";
import { X } from "@lucide/vue";
import { studyStages, type StudyCall, type StudyProgress } from "../../domain/agentStudy";
const props = defineProps<{ progress: StudyProgress | null; calls: StudyCall[]; preparing: boolean }>();
const emit = defineEmits<{ close: [] }>();
// 逐次查看调用，避免将整轮长文本同时放进 DOM。
const index = ref(0);
const call = computed(() => props.calls[index.value]);
/** 展示实际阶段名，历史版本的未知阶段仍可查看原始说明。 */
const callStage = computed(() => {
  const value = call.value?.stage;
  return value && Object.prototype.hasOwnProperty.call(studyStages, value) ? studyStages[value as keyof typeof studyStages] : value;
});
</script>
<template>
  <section class="study-details soft-scrollbar absolute bottom-full left-0 z-20 mb-2 overflow-y-auto rounded-xl border border-hairline bg-bg-paper p-3 text-[13px] shadow-lg"
    role="dialog" aria-label="学习笔记详情">
    <header class="flex items-center justify-between">
      <strong>学习笔记详情</strong>
      <button type="button" class="rounded-md p-1 hover:bg-bg-hover" aria-label="关闭学习笔记详情" @click="emit('close')"><X :size="15" /></button>
    </header>
    <p v-if="preparing" class="my-1 text-ink-2">{{ progress ? studyStages[progress.stage] : '正在准备' }} · 新增记录留到下次整理</p>
    <template v-if="progress && progress.stage !== 'collecting'">
      <div v-if="progress.total && preparing" class="my-2 flex items-center gap-2">
        <progress class="h-1.5 min-w-0 flex-1" aria-label="当前阶段进度" :value="progress.completed" :max="progress.total" />
        <span class="text-xs tabular-nums">{{ progress.completed }} / {{ progress.total }}</span>
      </div>
      <p>{{ progress.model }}<span v-if="progress.estimatedInput && preparing"> · {{ progress.stage === 'planning' ? '预计总输入' : '本批预计输入' }} {{ progress.estimatedInput.toLocaleString() }} Token</span></p>
      <p>对话 {{ progress.dialogues }} · 复习 {{ progress.reviews }} · 单词 {{ progress.words }}</p>
    </template>
    <template v-if="call">
      <div class="mt-2 flex items-center justify-between border-t border-hairline pt-2">
        <button type="button" class="ghost-btn" :disabled="!index" @click="index--">上一次</button>
        <span>调用 {{ index + 1 }} / {{ calls.length }}</span>
        <button type="button" class="ghost-btn" :disabled="index + 1 >= calls.length" @click="index++">下一次</button>
      </div>
      <div :key="index">
        <p>{{ callStage }} · 第 {{ call.batch }} 批 · 第 {{ call.attempt }} 次尝试 · {{ call.elapsedMs }} ms</p>
        <p class="text-ink-2">Token · 输入 {{ call.inputTokens ?? '—' }} · 输出 {{ call.outputTokens ?? '—' }} · 缓存读取 {{ call.cacheReadTokens ?? '—' }}</p>
        <p v-if="call.error" class="text-danger">{{ call.error }}</p>
        <details v-for="(label, field) in { system: '系统提示词', input: '输入', output: '输出' }" :key="field" class="mt-2">
          <summary class="cursor-pointer text-accent-strong">{{ label }}</summary>
          <pre class="soft-scrollbar mt-1 max-h-52 overflow-auto whitespace-pre-wrap rounded-lg bg-bg-side p-2 text-xs">{{ call[field] || '（空）' }}</pre>
        </details>
      </div>
    </template>
  </section>
</template>
<style scoped>
.study-details { width: min(100%, 460px); max-height: min(48vh, 480px); overflow-wrap: anywhere; }
</style>
