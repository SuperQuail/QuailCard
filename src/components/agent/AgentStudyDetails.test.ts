import { mount } from "@vue/test-utils";
import { expect, test } from "vitest";
import type { StudyCall } from "../../domain/agentStudy";
import AgentStudyDetails from "./AgentStudyDetails.vue";

/** 仅用内存文本模拟大批次和模型重试，不读取实际学习资料。 */
function sample(batch: number): StudyCall {
  return { stage: "generating", batch, attempt: 1, system: "按要点整理", input: "输入".repeat(12000),
    output: `第 ${batch} 批末尾`, inputTokens: 24000, outputTokens: null, cacheReadTokens: 0, elapsedMs: 1200, error: null };
}

test("长文本按调用分页，后续事件不打断阅读，错误和重试次数可查", async () => {
  const first = sample(1);
  const retry = { ...sample(2), attempt: 2, error: "模型暂不可用" };
  const wrapper = mount(AgentStudyDetails, { props: { progress: null, calls: [first, retry], preparing: true } });
  expect(wrapper.text()).toContain("生成中 · 第 1 批");
  expect(wrapper.findAll("pre")).toHaveLength(3);
  expect(wrapper.findAll("pre")[1].text()).toBe(first.input);
  expect(wrapper.text()).not.toContain(retry.error);
  await wrapper.findAll(".ghost-btn")[1].trigger("click");
  await wrapper.setProps({ calls: [first, retry, sample(3)], preparing: false });
  expect(wrapper.text()).toContain("调用 2 / 3");
  expect(wrapper.text()).toContain("第 2 次尝试");
  expect(wrapper.text()).toContain(retry.error);
  expect(wrapper.text()).not.toContain(first.output);
  await wrapper.findAll(".ghost-btn")[0].trigger("click");
  expect(wrapper.text()).toContain(first.output);
  await wrapper.get('[aria-label="关闭学习笔记详情"]').trigger("click");
  expect(wrapper.emitted("close")).toHaveLength(1);
  wrapper.unmount();
});
