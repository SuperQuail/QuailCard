<script setup lang="ts">
import { Brain, Flame, Layers, Zap } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { tagsOf } from "../../domain/tags";
import type { CardKind, NoteSummary, ReviewQueueFilter, ReviewQueueMode, StudyDashboard as StudyDashboardData } from "../../domain/types";
import StudyDashboard from "./StudyDashboard.vue";

/**
 * 复习启动页（考场组卷 + 学习看板）：
 * 支持按目录、标签、题型与模式（今日到期 / 顽固错题 / 考前突击）自由组卷，
 * 并可选择「仅练习，不改写复习排期」或临时忽略每日上限。
 */
const props = defineProps<{
  notes: NoteSummary[];
  folderNames: string[];
  dashboard: StudyDashboardData | null;
  dashboardLoading?: boolean;
  dashboardError?: string;
}>();

const emit = defineEmits<{
  start: [payload: { title: string; filter: ReviewQueueFilter; practiceOnly: boolean }];
  close: [];
}>();

const mode = ref<ReviewQueueMode>("due");
const order = ref<ReviewQueueFilter["order"]>("default");
const folder = ref("");
const tag = ref("");
const selectedKinds = ref<CardKind[]>([]);
const applyDailyLimits = ref(true);
const practiceOnly = ref(false);

/** 模式切换时设置合理默认：考前突击默认仅练习，不打乱正式 FSRS 排期。 */
watch(mode, (next) => {
  if (next === "cram") {
    practiceOnly.value = true;
  } else if (next === "due") {
    practiceOnly.value = false;
  }
});

/** 从当前 Vault 笔记摘要聚合所有唯一标签。 */
const availableTags = computed(() => {
  const set = new Set<string>();
  for (const note of props.notes) {
    for (const item of tagsOf(note)) {
      set.add(item);
    }
  }
  return [...set].sort((a, b) => a.localeCompare(b));
});

const modeOptions: Array<{ id: ReviewQueueMode; label: string; desc: string; icon: typeof Brain }> = [
  { id: "due", label: "今日到期", desc: "按间隔重复排期复习到期卡片", icon: Brain },
  { id: "wrong", label: "顽固错题", desc: "集中攻克答错与高遗忘卡片", icon: Flame },
  { id: "cram", label: "考前突击", desc: "无视排期，刷透选定范围全部卡片", icon: Zap },
];

const kindOptions: Array<{ id: CardKind; label: string }> = [
  { id: "qa", label: "问答" },
  { id: "cloze", label: "填空" },
  { id: "vocabulary", label: "单词" },
];

/** 切换某题型勾选状态（全不选表示不限题型）。 */
function toggleKind(kind: CardKind): void {
  if (selectedKinds.value.includes(kind)) {
    selectedKinds.value = selectedKinds.value.filter((item) => item !== kind);
  } else {
    selectedKinds.value = [...selectedKinds.value, kind];
  }
}

/** 构造可读的复习会话标题。 */
function buildTitle(): string {
  const base = mode.value === "due" ? "今日复习" : mode.value === "wrong" ? "顽固错题" : "考前突击";
  const parts: string[] = [];
  if (folder.value) parts.push(folder.value.split("/").pop() ?? folder.value);
  if (tag.value) parts.push(`#${tag.value}`);
  return parts.length > 0 ? `${base} · ${parts.join(" ")}` : base;
}

/** 组装筛选条件并启动复习。 */
function launch(): void {
  const filter: ReviewQueueFilter = {
    mode: mode.value,
    order: order.value,
    folder: folder.value || null,
    tag: tag.value || null,
    kinds: selectedKinds.value.length > 0 ? [...selectedKinds.value] : undefined,
    applyDailyLimits: mode.value === "due" ? applyDailyLimits.value : false,
  };
  emit("start", {
    title: buildTitle(),
    filter,
    practiceOnly: mode.value === "due" ? false : practiceOnly.value,
  });
}
</script>

<template>
  <div class="mx-auto w-full max-w-[720px] space-y-5 py-6">
    <StudyDashboard :dashboard="dashboard" :loading="dashboardLoading" :error="dashboardError" />

    <!-- 组卷考场区 -->
    <section class="rounded-xl border border-hairline bg-bg-paper p-5" aria-label="自定义组卷复习">
      <div class="flex items-center gap-2">
        <Layers :size="15" class="text-accent-strong" />
        <h2 class="text-[13px] font-semibold text-ink">开始一轮复习</h2>
      </div>

      <!-- 模式切换 -->
      <div class="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-3" role="radiogroup" aria-label="复习模式">
        <button
          v-for="item in modeOptions"
          :key="item.id"
          type="button"
          role="radio"
          :aria-checked="mode === item.id"
          class="rounded-lg border px-3.5 py-2.5 text-left transition"
          :class="mode === item.id ? 'border-accent bg-accent/10' : 'border-hairline bg-bg-side/50 hover:border-accent/50'"
          @click="mode = item.id"
        >
          <p class="flex items-center justify-between text-[12px] font-medium" :class="mode === item.id ? 'text-accent-strong' : 'text-ink'">
            <span class="inline-flex items-center gap-1.5"><component :is="item.icon" :size="13" />{{ item.label }}</span>
            <span v-if="item.id === 'wrong' && dashboard && dashboard.wrongCount > 0" class="rounded-full bg-danger/15 px-1.5 py-px text-[10px] font-semibold tabular-nums text-danger">
              {{ dashboard.wrongCount }}
            </span>
          </p>
          <p class="mt-1 text-[11px] leading-4 text-ink-3">{{ item.desc }}</p>
        </button>
      </div>

      <!-- 范围与题型筛选 -->
      <div class="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label class="block">
          <span class="mb-1 block text-[11px] text-ink-3">复习顺序</span>
          <select v-model="order" class="field-input h-8 text-[12px]" aria-label="复习顺序">
            <option value="default">模式默认</option>
            <option value="difficulty">难度从高到低</option>
            <option value="due">到期优先</option>
            <option value="weak">薄弱优先</option>
            <option value="random">随机</option>
            <option value="source">资料顺序</option>
          </select>
        </label>
        <label class="block">
          <span class="mb-1 block text-[11px] text-ink-3">按目录筛选</span>
          <select v-model="folder" class="field-input h-8 text-[12px]" aria-label="按目录筛选">
            <option value="">全部目录</option>
            <option v-for="dir in folderNames" :key="dir" :value="dir">{{ dir }}</option>
          </select>
        </label>

        <label class="block">
          <span class="mb-1 block text-[11px] text-ink-3">按标签筛选</span>
          <select v-model="tag" class="field-input h-8 text-[12px]" aria-label="按标签筛选">
            <option value="">全部标签</option>
            <option v-for="t in availableTags" :key="t" :value="t">#{{ t }}</option>
          </select>
        </label>
      </div>

      <div class="mt-3 flex flex-wrap items-center gap-2">
        <span class="text-[11px] text-ink-3">题型：</span>
        <button
          v-for="opt in kindOptions"
          :key="opt.id"
          type="button"
          class="rounded-full border px-2.5 py-0.5 text-[11px] transition"
          :class="selectedKinds.includes(opt.id)
            ? 'border-accent bg-accent/15 font-medium text-accent-strong'
            : 'border-hairline bg-bg-side/60 text-ink-2 hover:border-accent/50'"
          :aria-pressed="selectedKinds.includes(opt.id)"
          @click="toggleKind(opt.id)"
        >
          {{ opt.label }}
        </button>
        <span v-if="selectedKinds.length === 0" class="text-[11px] text-ink-3">默认全部题型</span>
      </div>

      <!-- 排期与每日上限开关 -->
      <div class="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-hairline pt-4">
        <label v-if="mode === 'due'" class="inline-flex cursor-pointer items-center gap-2 text-[12px] text-ink-2">
          <input v-model="applyDailyLimits" type="checkbox" class="accent-accent" />
          <span>遵守每日上限</span>
          <span v-if="dashboard" class="text-[11px] text-ink-3">
            （新卡 {{ dashboard.dailyNewLimit > 0 ? dashboard.dailyNewLimit : "不限" }} / 总计 {{ dashboard.dailyReviewLimit > 0 ? dashboard.dailyReviewLimit : "不限" }}）
          </span>
        </label>

        <label v-else class="inline-flex cursor-pointer items-center gap-2 text-[12px] text-ink-2">
          <input v-model="practiceOnly" type="checkbox" class="accent-accent" />
          <span>仅练习，不改写正式复习排期</span>
        </label>

        <button type="button" class="primary-btn !h-9 !px-5" @click="launch">
          {{ mode === "due" ? "开始今日复习" : mode === "wrong" ? "开始错题特训" : "开始考前突击" }}
        </button>
      </div>
    </section>
  </div>
</template>
