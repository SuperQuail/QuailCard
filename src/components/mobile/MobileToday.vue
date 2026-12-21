<script setup lang="ts">
import { computed } from "vue";
import { Play } from "@lucide/vue";
import type { HeatmapDay, NoteSummary, StudyDashboard } from "../../domain/types";

/**
 * 手机端「今日」一页纸：到期大数字、一个主按钮、一行统计 + 目标线、小热力图、最近编辑。
 * 只负责展示与派发事件，数据由壳层传入，不直接调用后端。
 */
const props = withDefaults(defineProps<{
  dashboard: StudyDashboard | null;
  notes: NoteSummary[];
  loading?: boolean;
  error?: string;
  /** 覆盖日期文案，测试里用来固定输出。 */
  todayLabel?: string;
}>(), { loading: false, error: "", todayLabel: "" });

const emit = defineEmits<{
  "start-review": [];
  "open-launcher": [];
  "open-note": [path: string];
}>();

/** 日期文案：默认取系统日期，测试可用 todayLabel 覆盖。 */
const dateLabel = computed<string>(() => {
  if (props.todayLabel) return props.todayLabel;
  const d = new Date();
  const weeks = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
  return `${d.getMonth() + 1}月${d.getDate()}日 ${weeks[d.getDay()]}`;
});

/** 最近编辑的 4 篇：按 mtime 倒序，壳层的 notes 顺序不可依赖。 */
const recentNotes = computed<NoteSummary[]>(() =>
  [...props.notes].sort((a, b) => b.mtime - a.mtime).slice(0, 4),
);

/** 单日复习量映射 5 档色阶，与桌面看板一致。 */
function heatLevelClass(day: HeatmapDay): string {
  if (day.count <= 0) return "bg-bg-side";
  if (day.count <= 5) return "bg-accent/25";
  if (day.count <= 15) return "bg-accent/50";
  if (day.count <= 35) return "bg-accent/75";
  return "bg-accent";
}

/** 今日复习目标进度（不限时返回 null）。 */
const goalPct = computed<number | null>(() => {
  const d = props.dashboard;
  if (!d || d.dailyReviewLimit <= 0) return null;
  return Math.min(100, Math.round((d.todayReviewed / d.dailyReviewLimit) * 100));
});
</script>

<template>
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pb-16 pt-2">
    <header class="flex items-end justify-between pb-2">
      <div>
        <p class="text-[12px] tracking-[0.06em] text-ink-3">{{ dateLabel }}</p>
        <h1 class="mt-0.5 text-[30px] font-semibold leading-tight tracking-tight">今日</h1>
      </div>
    </header>

    <p v-if="loading && !dashboard" class="py-10 text-center text-[12px] text-ink-3">正在汇总学习数据…</p>
    <p v-else-if="error && !dashboard" class="py-10 text-center text-[12px] text-danger">{{ error }}</p>

    <template v-else-if="dashboard">
      <section class="pb-6" aria-label="今日到期">
        <p class="text-[11px] tracking-[0.08em] text-ink-3">今日到期</p>
        <p class="mt-0.5 text-[72px] font-light leading-none tracking-tight tabular-nums">
          {{ dashboard.dueCount }}
          <span class="ml-2 align-baseline text-[18px] font-normal text-ink-3">张</span>
        </p>
        <p class="mt-2 text-[13px] text-ink-2">
          新卡上限 {{ dashboard.dailyNewLimit > 0 ? dashboard.dailyNewLimit : "不限" }} ·
          复习上限 {{ dashboard.dailyReviewLimit > 0 ? dashboard.dailyReviewLimit : "不限" }}
        </p>
        <button type="button" class="primary-btn mt-5 !h-12 w-full" @click="emit('start-review')">
          <Play :size="15" />开始复习
        </button>
        <div class="mt-4 flex gap-5 text-[13px] text-ink-2">
          <button type="button" class="underline decoration-hairline underline-offset-4" @click="emit('open-launcher')">
            顽固错题 {{ dashboard.wrongCount }}
          </button>
          <button type="button" class="underline decoration-hairline underline-offset-4" @click="emit('open-launcher')">
            考前突击
          </button>
        </div>
      </section>

      <section class="border-t border-hairline py-5" aria-label="今日进度">
        <div class="flex gap-9">
          <div>
            <b class="block text-[22px] font-light tracking-tight tabular-nums">{{ dashboard.todayReviewed }}</b>
            <span class="text-[12px] text-ink-3">已复习</span>
          </div>
          <div>
            <b class="block text-[22px] font-light tracking-tight tabular-nums">{{ dashboard.todayNewLearned }}</b>
            <span class="text-[12px] text-ink-3">新学</span>
          </div>
          <div>
            <b class="block text-[22px] font-light tracking-tight tabular-nums">{{ dashboard.streakDays }}</b>
            <span class="text-[12px] text-ink-3">连续打卡</span>
          </div>
        </div>
        <div class="mt-4">
          <div class="h-0.5 overflow-hidden rounded bg-bg-active">
            <div v-if="goalPct !== null" class="h-full bg-accent" :style="{ width: `${goalPct}%` }" />
          </div>
          <p class="mt-2 text-[12px] text-ink-3">
            <template v-if="dashboard.dailyReviewLimit > 0">今日目标 {{ dashboard.todayReviewed }} / {{ dashboard.dailyReviewLimit }}</template>
            <template v-else>今日已复习 {{ dashboard.todayReviewed }} 张，不限量</template>
          </p>
        </div>
      </section>

      <section class="flex items-center justify-between gap-4 border-t border-hairline py-5" aria-label="近 12 周">
        <div>
          <p class="text-[11px] text-ink-3">近 12 周</p>
          <p class="mt-1 text-[12px] text-ink-3">连续 {{ dashboard.streakDays }} 天</p>
        </div>
        <div class="grid grid-flow-col grid-rows-7 gap-[2px]" role="img" aria-label="近 12 周学习热力图">
          <span
            v-for="day in dashboard.heatmap"
            :key="day.date"
            class="size-[9px] rounded-[2px]"
            :class="heatLevelClass(day)"
            :title="`${day.date}：复习 ${day.count} 张`"
          />
        </div>
      </section>

      <section class="border-t border-hairline pt-5">
        <p class="text-[11px] tracking-[0.08em] text-ink-3">最近编辑</p>
        <button
          v-for="note in recentNotes"
          :key="note.path"
          type="button"
          class="flex w-full flex-col items-start border-b border-hairline py-3.5 text-left"
          @click="emit('open-note', note.path)"
        >
          <span class="text-[15.5px] font-medium">{{ note.title }}</span>
          <span class="mt-1 flex items-center gap-2 text-[11.5px] text-ink-3">
            <template v-if="note.dueCount > 0">到期 {{ note.dueCount }}</template>
            <template v-else>今日无到期</template>
          </span>
        </button>
      </section>
    </template>
  </div>
</template>