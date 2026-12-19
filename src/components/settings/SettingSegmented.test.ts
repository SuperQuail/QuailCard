import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import SettingSegmented from "./SettingSegmented.vue";

const options = [
  { id: "compact", label: "紧凑" },
  { id: "standard", label: "标准" },
];

describe("设置分段选择", () => {
  test("用原生单选框渲染全部选项，并标出当前值", () => {
    const wrapper = mount(SettingSegmented, { props: { modelValue: "standard", options, name: "font-size", label: "正文字号" } });
    const group = wrapper.get('[role="radiogroup"]');
    expect(group.attributes("aria-label")).toBe("正文字号");
    const inputs = wrapper.findAll('input[type="radio"]');
    expect(inputs.map((input) => input.attributes("value"))).toEqual(["compact", "standard"]);
    expect(inputs.every((input) => input.attributes("name") === "font-size")).toBe(true);
    expect((inputs[1].element as HTMLInputElement).checked).toBe(true);
    expect(wrapper.text()).toContain("紧凑");
    wrapper.unmount();
  });

  test("选中其他选项时上抛新值", async () => {
    const wrapper = mount(SettingSegmented, { props: { modelValue: "standard", options, name: "font-size", label: "正文字号" } });
    await wrapper.get('input[value="compact"]').trigger("change");
    expect(wrapper.emitted("update:modelValue")).toEqual([["compact"]]);
    wrapper.unmount();
  });
});
