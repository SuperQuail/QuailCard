<script setup lang="ts">
import { Flame, LoaderCircle } from "@lucide/vue";
import { computed } from "vue";
import type { HeatmapDay, StudyDashboard } from "../../domain/types";

/**
 * 学习看板与近 12 周热力图展示组件。
 * 只负责将后端汇总的学习进度、熟练度分布与热力图可视化，不持有业务状态。
 */
const props = defineProps<{
  dashboard: StudyDashboard | null;
  loading?: boolean;
  error?: string;
}>();

/** 根据单日复习量映射 5 档柔和护眼色阶。 */
function heatLevelClass(day: HeatmapDay): string {
  if (day.count <= 0) return "bg-bg-side";
  if (day.count <= 5) return "bg-accent/25";
  if (day.count <= 15) return "bg-accent/50";
  if (day.count <= 35) return "bg-accent/75";
  return "bg-accent";
}

/** 4 档熟练度分布比例，用于横向占比条。 */
const masterySegments = computed(() => {
  const data = props.dashboard;
  if (!data || data.totalCards <= 0) return [];
  const total = data.totalCards;
  return [
    { id: "mature", label: "已掌握", count: data.matureCount, pct: (data.matureCount / total) * 100, color: "bg-success/80" },
    { id: "young", label: "巩固中", count: data.youngCount, pct: (data.youngCount / total) * 100, color: "bg-accent/65" },
    { id: "learning", label: "学习中", count: data.learningCount, pct: (data.learningCount / total) * 100, color: "bg-warning/75" },
    { id: "new", label: "新卡", count: data.newCount, pct: (data.newCount / total) * 100, color: "bg-ink-3/25" },
  ];
});

/** 今日复习限额进度百分比（不限时返回 null）。 */
const dailyProgressPct = computed(() => {
  const data = props.dashboard;
  if (!data || data.dailyReviewLimit <= 0) return null;
  return Math.min(100, Math.round((data.todayReviewed / data.dailyReviewLimit) * 100));
});
</script>

<template>
  <section class="rounded-xl border border-hairline bg-bg-paper p-5" aria-label="学习看板">
    <div v-if="loading && !dashboard" class="flex items-center justify-center gap-2 py-8 text-[12px] text-ink-3">
      <LoaderCircle :size="14" class="animate-spin text-accent-strong" />正在汇总学习数据…
    </div>
    <p v-else-if="error && !dashboard" class="py-6 text-center text-[12px] text-danger">{{ error }}</p>

    <template v-else-if="dashboard">
      <!-- 顶部四项关键指标 -->
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div class="rounded-lg bg-bg-side/70 px-3.5 py-3">
          <p class="text-[11px] text-ink-3">今日已复习</p>
          <p class="mt-1 flex items-baseline gap-1 text-[20px] font-semibold tabular-nums text-ink">
            {{ dashboard.todayReviewed }}
            <span class="text-[11px] font-normal text-ink-3">
              {{ dashboard.dailyReviewLimit > 0 ? `/ ${dashboard.dailyReviewLimit}` : "不限" }}
            </span>
          </p>
          <div v-if="dailyProgressPct !== null" class="mt-1.5 h-1 overflow-hidden rounded-full bg-bg-paper">
            <div class="h-full bg-accent transition-all" :style="{ width: `${dailyProgressPct}%` }" />
          </div>
        </div>

        <div class="rounded-lg bg-bg-side/70 px-3.5 py-3">
          <p class="text-[11px] text-ink-3">今日新学</p>
          <p class="mt-1 flex items-baseline gap-1 text-[20px] font-semibold tabular-nums text-ink">
            {{ dashboard.todayNewLearned }}
            <span class="text-[11px] font-normal text-ink-3">
              {{ dashboard.dailyNewLimit > 0 ? `/ ${dashboard.dailyNewLimit}` : "不限" }}
            </span>
          </p>
        </div>

        <div class="rounded-lg bg-bg-side/70 px-3.5 py-3">
          <p class="text-[11px] text-ink-3">连续打卡</p>
          <p class="mt-1 flex items-center gap-1 text-[20px] font-semibold tabular-nums text-ink">
            <Flame :size="16" class="text-warning" />{{ dashboard.streakDays }}
            <span class="text-[11px] font-normal text-ink-3">天</span>
          </p>
        </div>

        <div class="rounded-lg bg-bg-side/70 px-3.5 py-3">
          <p class="text-[11px] text-ink-3">待复习 / 错题</p>
          <p class="mt-1 flex items-baseline gap-1.5 text-[20px] font-semibold tabular-nums">
            <span class="text-accent-strong">{{ dashboard.dueCount }}</span>
            <span class="text-[12px] font-normal text-ink-3">/</span>
            <span :class="dashboard.wrongCount > 0 ? 'text-danger' : 'text-ink-3'">{{ dashboard.wrongCount }}</span>
          </p>
        </div>
      </div>

      <!-- 熟练度分布 -->
      <div class="mt-4">
        <div class="mb-1.5 flex items-center justify-between text-[11px] text-ink-3">
          <span>卡片熟练度分布</span>
          <span class="tabular-nums">共 {{ dashboard.totalCards }} 张</span>
        </div>
        <div class="flex h-2 overflow-hidden rounded-full bg-bg-side">
          <div
            v-for="seg in masterySegments"
            :key="seg.id"
            :class="seg.color"
            :style="{ width: `${seg.pct}%` }"
            :title="`${seg.label}：${seg.count} 张`"
          />
        </div>
        <div class="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-ink-3">
          <span v-for="seg in masterySegments" :key="seg.id" class="inline-flex items-center gap-1.5 tabular-nums">
            <span class="size-2 rounded-full" :class="seg.color" />{{ seg.label }} {{ seg.count }}
          </span>
        </div>
      </div>

      <!-- 近 12 周复习热力图 -->
      <div class="mt-5 border-t border-hairline pt-4">
        <div class="mb-2 flex items-center justify-between text-[11px] text-ink-3">
          <span>近 12 周学习热力图</span>
          <span class="flex items-center gap-1 text-[10px]">
            少
            <span class="size-2.5 rounded-[2px] bg-bg-side" />
            <span class="size-2.5 rounded-[2px] bg-accent/25" />
            <span class="size-2.5 rounded-[2px] bg-accent/50" />
            <span class="size-2.5 rounded-[2px] bg-accent/75" />
            <span class="size-2.5 rounded-[2px] bg-accent" />
            多
          </span>
        </div>
        <div class="overflow-x-auto pb-1">
          <div class="grid w-fit grid-flow-col grid-rows-7 gap-1" role="img" aria-label="近 12 周每日复习热力图">
            <div
              v-for="day in dashboard.heatmap"
              :key="day.date"
              class="size-3 rounded-[2px] transition-colors"
              :class="heatLevelClass(day)"
              :title="`${day.date}：复习 ${day.count} 张`"
            />
          </div>
        </div>
      </div>
    </template>
  </section>
</template>
