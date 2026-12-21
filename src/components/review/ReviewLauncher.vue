<script setup lang="ts">
import { Brain, ChevronRight, Flame, Play, Zap } from "@lucide/vue";
import { computed, ref, watch } from "vue";
import { tagsOf } from "../../domain/tags";
import type { CardKind, NoteSummary, ReviewQueueFilter, ReviewQueueMode, StudyDashboard as StudyDashboardData } from "../../domain/types";
import StudyDashboard from "./StudyDashboard.vue";

/**
 * 复习看板 + 组卷（一页纸）：顶部只有今日到期的大数字与主按钮，
 * 「自定义组卷」折叠在页面最后一行，点开后才是模式、顺序、目录、标签、题型、每日上限与练习模式。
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
const composeOpen = ref(false);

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

/** 组卷主按钮文案：随当前选中的模式切换。 */
const startLabel = computed(() => (mode.value === "due" ? "开始今日复习" : mode.value === "wrong" ? "开始错题特训" : "开始考前突击"));

/** 折叠行摘要：顽固错题数取真实看板字段，不虚构数量。 */
const composeSummary = computed(() => (props.dashboard ? `今日到期 · 顽固错题 ${props.dashboard.wrongCount} · 考前突击` : "今日到期 · 顽固错题 · 考前突击"));

/** 切换某题型勾选状态（全不选表示不限题型）。 */
function toggleKind(kind: CardKind): void {
  if (selectedKinds.value.includes(kind)) {
    selectedKinds.value = selectedKinds.value.filter((item) => item !== kind);
  } else {
    selectedKinds.value = [...selectedKinds.value, kind];
  }
}

/** 构造可读的复习会话标题（标题携带当前目录/标签范围）。 */
function buildTitle(selected: ReviewQueueMode = mode.value): string {
  const base = selected === "due" ? "今日复习" : selected === "wrong" ? "顽固错题" : "考前突击";
  const parts: string[] = [];
  if (folder.value) parts.push(folder.value.split("/").pop() ?? folder.value);
  if (tag.value) parts.push(`#${tag.value}`);
  return parts.length > 0 ? `${base} · ${parts.join(" ")}` : base;
}

/** 按当前顺序、范围与题型组装筛选条件；每日上限只对今日到期生效。 */
function buildFilter(selected: ReviewQueueMode): ReviewQueueFilter {
  return {
    mode: selected,
    order: order.value,
    folder: folder.value || null,
    tag: tag.value || null,
    kinds: selectedKinds.value.length > 0 ? [...selectedKinds.value] : undefined,
    applyDailyLimits: selected === "due" ? applyDailyLimits.value : false,
  };
}

/** 自定义组卷：按选中的模式启动；今日到期始终走正式复习。 */
function launch(): void {
  emit("start", {
    title: buildTitle(),
    filter: buildFilter(mode.value),
    practiceOnly: mode.value === "due" ? false : practiceOnly.value,
  });
}

/** 顶部主按钮：以「今日到期」组卷启动正式复习，沿用当前筛选范围。 */
function startDue(): void {
  emit("start", { title: buildTitle("due"), filter: buildFilter("due"), practiceOnly: false });
}

/** 顶部次按钮：沿用今日到期范围仅练习，不改写正式复习排期。 */
function startDuePractice(): void {
  emit("start", { title: buildTitle("due"), filter: buildFilter("due"), practiceOnly: true });
}
</script>

<template>
  <div class="mx-auto w-full max-w-[760px] px-5 py-8 sm:px-10 sm:py-12">
    <StudyDashboard :dashboard="dashboard" :loading="dashboardLoading" :error="dashboardError">
      <template #actions>
        <button type="button" class="primary-btn !h-10 !px-6" @click="startDue">
          <Play :size="14" />开始今日复习
        </button>
        <button type="button" class="ghost-btn !h-10 !px-4" @click="startDuePractice">仅练习，不改排期</button>
      </template>
    </StudyDashboard>

    <!-- 组卷折叠在页面最后一行，点开才露出原有全部筛选 -->
    <section class="mt-6 border-t border-hairline" aria-label="自定义组卷复习">
      <button
        type="button"
        class="flex w-full items-center gap-2 py-4 text-left"
        :aria-expanded="composeOpen"
        aria-controls="review-compose-body"
        @click="composeOpen = !composeOpen"
      >
        <ChevronRight :size="15" class="shrink-0 text-ink-3 transition-transform" :class="composeOpen ? 'rotate-90' : ''" />
        <span class="text-[13.5px] font-medium text-ink">自定义组卷</span>
        <span class="ml-auto hidden min-w-0 truncate text-[12px] text-ink-3 sm:block">{{ composeSummary }}</span>
      </button>

      <div v-if="composeOpen" id="review-compose-body" class="pb-5">
        <!-- 模式切换 -->
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-3" role="radiogroup" aria-label="复习模式">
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
            {{ startLabel }}
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
