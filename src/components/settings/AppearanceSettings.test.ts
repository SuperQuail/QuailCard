import { mount } from "@vue/test-utils";
import { describe, expect, test } from "vitest";
import AppearanceSettings from "./AppearanceSettings.vue";

/** 外观设置的必需 props：四项偏好各给一个与默认值不同的值，便于验证选中态来自 props。 */
const baseProps = {
  theme: "dark" as const,
  fontSize: "standard" as const,
  editorLineWidth: "wide" as const,
  editorFontFamily: "sans" as const,
};

/** 按单选框组名取组，再取组内某个取值对应的原生单选框。 */
function option(wrapper: ReturnType<typeof mount>, name: string, value: string) {
  return wrapper.get(`input[name="${name}"][value="${value}"]`);
}

describe("外观设置", () => {
  test("按小节分组，四个偏好各自是一个分段单选组", () => {
    const wrapper = mount(AppearanceSettings, { props: baseProps });
    expect(wrapper.findAll(".setting-section-title").map((title) => title.text())).toEqual(["主题", "正文排版"]);
    expect(wrapper.findAll('[role="radiogroup"]').map((group) => group.attributes("aria-label"))).toEqual([
      "界面主题",
      "正文字号",
      "阅读行宽",
      "正文字体",
    ]);
    // 每组的所有选项都在行内渲染成单选框，而不是藏在下拉列表里。
    expect(wrapper.findAll('input[type="radio"]')).toHaveLength(10);
    wrapper.unmount();
  });

  test("选中态跟随 props，切换选项上抛对应事件", async () => {
    const wrapper = mount(AppearanceSettings, { props: baseProps });
    expect((option(wrapper, "theme", "dark").element as HTMLInputElement).checked).toBe(true);
    expect((option(wrapper, "theme", "light").element as HTMLInputElement).checked).toBe(false);
    expect((option(wrapper, "font-size", "standard").element as HTMLInputElement).checked).toBe(true);
    expect((option(wrapper, "line-width", "wide").element as HTMLInputElement).checked).toBe(true);
    expect((option(wrapper, "font-family", "sans").element as HTMLInputElement).checked).toBe(true);

    await option(wrapper, "theme", "light").trigger("change");
    await option(wrapper, "font-size", "large").trigger("change");
    await option(wrapper, "line-width", "comfortable").trigger("change");
    await option(wrapper, "font-family", "serif").trigger("change");

    expect(wrapper.emitted("update-theme")).toEqual([["light"]]);
    expect(wrapper.emitted("update-font-size")).toEqual([["large"]]);
    expect(wrapper.emitted("update-editor-line-width")).toEqual([["comfortable"]]);
    expect(wrapper.emitted("update-editor-font-family")).toEqual([["serif"]]);
    wrapper.unmount();
  });

  test("未传入的排版偏好回落到默认值", () => {
    const wrapper = mount(AppearanceSettings, { props: { theme: "light" as const, fontSize: "comfortable" as const } });
    expect((option(wrapper, "line-width", "comfortable").element as HTMLInputElement).checked).toBe(true);
    expect((option(wrapper, "font-family", "serif").element as HTMLInputElement).checked).toBe(true);
    wrapper.unmount();
  });
});
