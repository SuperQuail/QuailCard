import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import type { NoteSummary, StudyDashboard } from "../../domain/types";
import MobileToday from "./MobileToday.vue";

/** 构造一份最小看板数据，只覆盖组件读取的字段。 */
function dashboard(): StudyDashboard {
  return {
    dueCount: 23,
    totalCards: 1284,
    todayReviewed: 18,
    todayNewLearned: 6,
    streakDays: 12,
    newCount: 10,
    learningCount: 20,
    youngCount: 40,
    matureCount: 30,
    wrongCount: 5,
    dailyNewLimit: 20,
    dailyReviewLimit: 40,
    heatmap: [{ date: "2026-12-21", count: 7 }, { date: "2026-12-20", count: 0 }],
  };
}

/** 构造两条笔记，mtime 故意倒序，验证组件自己按时间排序。 */
function notes(): NoteSummary[] {
  return [
    { path: "a.md", title: "旧笔记", tagsJson: "[]", aliases: [], cardCount: 0, dueCount: 0, mtime: 1 },
    { path: "b.md", title: "新笔记", tagsJson: "[]", aliases: [], cardCount: 2, dueCount: 2, mtime: 2 },
  ];
}

describe("MobileToday", () => {
  test("展示到期数与统计，点击开始复习派发事件", async () => {
    const wrapper = mount(MobileToday, { props: { dashboard: dashboard(), notes: notes(), todayLabel: "12月21日 周一" } });
    expect(wrapper.text()).toContain("12月21日 周一");
    expect(wrapper.text()).toContain("今日到期");
    expect(wrapper.text()).toContain("23");
    expect(wrapper.text()).toContain("今日目标 18 / 40");
    const start = wrapper.findAll("button").find((item) => item.text().includes("开始复习"))!;
    await start.trigger("click");
    expect(wrapper.emitted("start-review")).toEqual([[]]);
    wrapper.unmount();
  });

  test("最近编辑按 mtime 倒序，点击笔记派发 open-note", async () => {
    const wrapper = mount(MobileToday, { props: { dashboard: dashboard(), notes: notes() } });
    const rows = wrapper.findAll("section:last-of-type button");
    expect(rows[0].text()).toContain("新笔记");
    expect(rows[1].text()).toContain("旧笔记");
    await rows[0].trigger("click");
    expect(wrapper.emitted("open-note")).toEqual([["b.md"]]);
    wrapper.unmount();
  });

  test("加载失败时展示错误，没有数据时不渲染主操作", () => {
    const wrapper = mount(MobileToday, { props: { dashboard: null, notes: [], error: "读取看板失败" } });
    expect(wrapper.text()).toContain("读取看板失败");
    expect(wrapper.text()).not.toContain("开始复习");
    wrapper.unmount();
  });
});