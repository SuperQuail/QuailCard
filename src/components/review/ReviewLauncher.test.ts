import { mount } from "@vue/test-utils";
import { expect, test } from "vitest";
import ReviewLauncher from "./ReviewLauncher.vue";

test.each(["default", "difficulty", "due", "weak", "random", "source"])("复习中心提交 %s 顺序", async order => {
  const wrapper = mount(ReviewLauncher, {
    props: { notes: [], folderNames: [], dashboard: null },
    global: { stubs: { StudyDashboard: true } },
  });
  const select = wrapper.get<HTMLSelectElement>('select[aria-label="复习顺序"]');
  expect(select.element.value).toBe("default");
  await select.setValue(order);
  await wrapper.get("button.primary-btn").trigger("click");
  expect(wrapper.emitted("start")?.[0][0]).toMatchObject({ filter: { mode: "due", order } });
  wrapper.unmount();
});
