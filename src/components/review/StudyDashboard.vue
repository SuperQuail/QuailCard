<script setup lang="ts">
import { LoaderCircle } from "@lucide/vue";
import { computed } from "vue";
import type { HeatmapDay, StudyDashboard } from "../../domain/types";

/**
 * 学习看板（一页纸）：日期与每日上限、今日到期大数字、一行统计 + 目标线，近 7 天与近 12 周两张小图。
 * 只把后端汇总渲染成可扫读的事实，不持有业务状态，也不再套卡片墙。
 */
const props = withDefaults(defineProps<{
  dashboard: StudyDashboard | null;
  loading?: boolean;
  error?: string;
  /** 覆盖日期文案，测试里用来固定输出。 */
  todayLabel?: string;
}>(), { loading: false, error: "", todayLabel: "" });

/** 日期文案：默认取系统日期，测试可用 todayLabel 覆盖。 */
const dateLabel = computed<string>(() => {
  if (props.todayLabel) return props.todayLabel;
  const d = new Date();
  const weeks = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
  return `${d.getMonth() + 1}月${d.getDate()}日 ${weeks[d.getDay()]}`;
});

/** 每日上限说明：0 表示不限量，避免显示成「上限 0 张」。 */
const limitLabel = computed<string>(() => {
  const data = props.dashboard;
  if (!data) return "";
  const review = data.dailyReviewLimit > 0 ? `复习 ${data.dailyReviewLimit}` : "复习不限";
  const fresh = data.dailyNewLimit > 0 ? `新卡 ${data.dailyNewLimit}` : "新卡不限";
  return `每日上限 ${review} · ${fresh}`;
});

/** 今日复习目标完成百分比（不设上限时返回 null）。 */
const goalPct = computed<number | null>(() => {
  const data = props.dashboard;
  if (!data || data.dailyReviewLimit <= 0) return null;
  return Math.min(100, Math.round((data.todayReviewed / data.dailyReviewLimit) * 100));
});

/** 最近 7 天真实复习量：heatmap 以今天结尾，取末 7 天即可。 */
const recentDays = computed<HeatmapDay[]>(() => (props.dashboard?.heatmap ?? []).slice(-7));

/** 近 7 天合计与峰值，用于把柱图压成一句可读摘要。 */
const recentSummary = computed(() => {
  const days = recentDays.value;
  const total = days.reduce((sum, day) => sum + day.count, 0);
  const peak = days.reduce<HeatmapDay | null>((best, day) => (!best || day.count > best.count ? day : best), null);
  return { total, peak };
});

/** 近 7 天摘要文案：无数据时也保持可读，不显示「最多 0 张」。 */
const recentNote = computed<string>(() => {
  const { total, peak } = recentSummary.value;
  return peak ? `共 ${total} 张 · 最多 ${peak.count} 张` : `共 ${total} 张`;
});

/** 单日柱高：按近 7 天最大值归一化，零值留一条底线而不是消失。 */
function sparkHeight(day: HeatmapDay): string {
  const max = Math.max(1, ...recentDays.value.map((item) => item.count));
  return day.count > 0 ? `${Math.max(8, Math.round((day.count / max) * 100))}%` : "2px";
}

/** 单日复习量映射 5 档柔和色阶，与手机端看板保持一致。 */
function heatLevelClass(day: HeatmapDay): string {
  if (day.count <= 0) return "bg-bg-side";
  if (day.count <= 5) return "bg-accent/25";
  if (day.count <= 15) return "bg-accent/50";
  if (day.count <= 35) return "bg-accent/75";
  return "bg-accent";
}
</script>

<template>
  <section aria-label="学习看板">
    <div v-if="loading && !dashboard" class="flex items-center justify-center gap-2 py-12 text-[12px] text-ink-3">
      <LoaderCircle :size="14" class="animate-spin text-accent-strong" />正在汇总学习数据…
    </div>
    <p v-else-if="error && !dashboard" class="py-10 text-center text-[12px] text-danger">{{ error }}</p>

    <template v-else-if="dashboard">
      <p class="text-[12.5px] text-ink-3">{{ dateLabel }} · {{ limitLabel }}</p>

      <section class="pt-4" aria-label="今日到期">
        <p class="text-[11px] tracking-[0.08em] text-ink-3">今日到期</p>
        <p class="mt-1 flex items-baseline gap-2 leading-none text-ink">
          <span class="text-[64px] font-light tracking-tight tabular-nums sm:text-[76px]">{{ dashboard.dueCount }}</span>
          <span class="text-[15px] font-normal text-ink-3">张</span>
        </p>
        <p class="mt-2 text-[12.5px] leading-5 text-ink-2">
          总卡片 {{ dashboard.totalCards }} · 新卡 {{ dashboard.newCount }} · 学习中 {{ dashboard.learningCount }} · 错题 {{ dashboard.wrongCount }}
        </p>
        <div v-if="$slots.actions" class="mt-6 flex flex-wrap items-center gap-2">
          <slot name="actions" />
        </div>
      </section>

      <section class="mt-6 border-t border-hairline pt-5" aria-label="今日进度">
        <div class="flex flex-wrap items-end gap-x-10 gap-y-4">
          <div class="flex flex-col gap-0.5">
            <b class="text-[24px] leading-tight font-light tracking-tight tabular-nums text-ink">{{ dashboard.todayReviewed }}</b>
            <span class="text-[12px] text-ink-3">已复习</span>
          </div>
          <div class="flex flex-col gap-0.5">
            <b class="text-[24px] leading-tight font-light tracking-tight tabular-nums text-ink">{{ dashboard.todayNewLearned }}</b>
            <span class="text-[12px] text-ink-3">新学</span>
          </div>
          <div class="flex flex-col gap-0.5">
            <b class="text-[24px] leading-tight font-light tracking-tight tabular-nums text-ink">
              {{ dashboard.streakDays }}<i class="ml-1 text-[12px] font-normal not-italic text-ink-3">天</i>
            </b>
            <span class="text-[12px] text-ink-3">连续打卡</span>
          </div>
          <div class="min-w-[150px] flex-1">
            <div class="h-0.5 overflow-hidden rounded bg-bg-active">
              <div v-if="goalPct !== null" class="h-full rounded bg-accent" :style="{ width: `${goalPct}%` }" />
            </div>
            <p class="mt-2 text-[12px] text-ink-3">
              <template v-if="goalPct !== null">今日目标 {{ dashboard.todayReviewed }} / {{ dashboard.dailyReviewLimit }}</template>
              <template v-else>今日已复习 {{ dashboard.todayReviewed }} 张，不限量</template>
            </p>
          </div>
        </div>
      </section>

      <section class="mt-6 grid grid-cols-1 gap-x-12 gap-y-5 border-t border-hairline pt-5 sm:grid-cols-2" aria-label="学习趋势">
        <div>
          <p class="text-[11px] tracking-[0.08em] text-ink-3">近 7 天</p>
          <div class="mt-3 flex h-9 items-end gap-1.5" role="img" aria-label="近 7 天每日复习量">
            <span
              v-for="(day, i) in recentDays"
              :key="day.date"
              class="min-w-0 flex-1 rounded-t-[2px]"
              :class="i === recentDays.length - 1 ? 'bg-accent' : 'bg-accent/30'"
              :style="{ height: sparkHeight(day) }"
              :title="`${day.date}：复习 ${day.count} 张`"
            />
          </div>
          <p class="mt-2 text-[11.5px] text-ink-3">{{ recentNote }}</p>
        </div>
        <div>
          <p class="text-[11px] tracking-[0.08em] text-ink-3">近 12 周</p>
          <div class="mt-3 grid w-fit grid-flow-col grid-rows-7 gap-[2px]" role="img" aria-label="近 12 周每日复习热力图">
            <div
              v-for="day in dashboard.heatmap"
              :key="day.date"
              class="size-[9px] rounded-[2px]"
              :class="heatLevelClass(day)"
              :title="`${day.date}：复习 ${day.count} 张`"
            />
          </div>
          <p class="mt-2 text-[11.5px] text-ink-3">连续 {{ dashboard.streakDays }} 天</p>
        </div>
      </section>
    </template>
  </section>
</template>
