import { mount } from "@vue/test-utils";
import { expect, test } from "vitest";
import ReviewLauncher from "./ReviewLauncher.vue";
import type { StudyDashboard } from "../../domain/types";

/** 最小看板数据：用于验证折叠摘要与顶部按钮文案，日期由组件自行计算。 */
const dashboard: StudyDashboard = {
  dueCount: 23,
  totalCards: 40,
  todayReviewed: 8,
  todayNewLearned: 3,
  streakDays: 5,
  newCount: 10,
  learningCount: 5,
  youngCount: 15,
  matureCount: 10,
  wrongCount: 4,
  dailyNewLimit: 25,
  dailyReviewLimit: 150,
  heatmap: [
    { date: "2026-11-24", count: 6 },
    { date: "2026-11-25", count: 8 },
  ],
};

/** 展开最后一行折叠的「自定义组卷」，返回当前包装器。 */
async function openCompose(wrapper: ReturnType<typeof mount>) {
  await wrapper.get('button[aria-expanded="false"]').trigger("click");
  return wrapper;
}

test.each(["default", "difficulty", "due", "weak", "random", "source"])("复习中心提交 %s 顺序", async order => {
  const wrapper = mount(ReviewLauncher, { props: { notes: [], folderNames: [], dashboard: null } });
  await openCompose(wrapper);
  const select = wrapper.get<HTMLSelectElement>('select[aria-label="复习顺序"]');
  expect(select.element.value).toBe("default");
  await select.setValue(order);
  await wrapper.get('section[aria-label="自定义组卷复习"] button.primary-btn').trigger("click");
  expect(wrapper.emitted("start")?.[0][0]).toMatchObject({ filter: { mode: "due", order } });
  wrapper.unmount();
});

test("自定义组卷默认折叠，展开才露出模式与全部筛选", async () => {
  const wrapper = mount(ReviewLauncher, { props: { notes: [], folderNames: [], dashboard } });
  expect(wrapper.get("button[aria-expanded]").attributes("aria-expanded")).toBe("false");
  expect(wrapper.find('select[aria-label="复习顺序"]').exists()).toBe(false);
  expect(wrapper.findAll('[role="radio"]')).toHaveLength(0);
  expect(wrapper.text()).toContain("自定义组卷");
  expect(wrapper.text()).toContain("今日到期 · 顽固错题 4 · 考前突击");

  await openCompose(wrapper);
  expect(wrapper.get("button[aria-expanded]").attributes("aria-expanded")).toBe("true");
  expect(wrapper.find('select[aria-label="复习顺序"]').exists()).toBe(true);
  expect(wrapper.find('select[aria-label="按目录筛选"]').exists()).toBe(true);
  expect(wrapper.find('select[aria-label="按标签筛选"]').exists()).toBe(true);
  expect(wrapper.findAll('[role="radio"]')).toHaveLength(3);
  expect(wrapper.text()).toContain("遵守每日上限");

  await wrapper.get("button[aria-expanded]").trigger("click");
  expect(wrapper.find('select[aria-label="复习顺序"]').exists()).toBe(false);
});

test("顶部的唯一主按钮与仅练习按钮都以今日到期组卷", async () => {
  const wrapper = mount(ReviewLauncher, { props: { notes: [], folderNames: [], dashboard } });
  const primary = wrapper.findAll("button").find((btn) => btn.classes().includes("primary-btn"));
  expect(primary?.text()).toContain("开始今日复习");
  await primary!.trigger("click");
  expect(wrapper.emitted("start")?.[0][0]).toMatchObject({
    title: "今日复习",
    filter: { mode: "due", order: "default", folder: null, tag: null, applyDailyLimits: true },
    practiceOnly: false,
  });

  const practice = wrapper.findAll("button").find((btn) => btn.text() === "仅练习，不改排期");
  expect(practice).toBeDefined();
  await practice!.trigger("click");
  expect(wrapper.emitted("start")?.[1][0]).toMatchObject({ practiceOnly: true, filter: { mode: "due" } });
});
