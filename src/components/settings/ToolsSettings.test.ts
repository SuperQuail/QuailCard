import { mount } from "@vue/test-utils";
import { describe, expect, test, vi } from "vitest";
import ToolsSettings from "./ToolsSettings.vue";
import { loadVideoToolState, videoState } from "../../services/stores/videoStore";

/**
 * 视频 store 的替身：真实 store 会连带加载后端 API 与任务控制器，这里只保留列表徽标读取的
 * 登录态字段，并保持 reactive，使登录态赋值能驱动视图更新。
 */
vi.mock("../../services/stores/videoStore", async () => {
  const { reactive } = await import("vue");
  return {
    videoState: reactive({ open: false, login: null, avatar: "" }),
    loadVideoToolState: vi.fn(),
  };
});

/** 写入登录态：未登录时整个 login 置空，模拟后端尚未返回状态。 */
function setLoggedIn(loggedIn: boolean): void {
  videoState.login = loggedIn
    ? { state: "confirmed", message: "", image: "", loggedIn: true }
    : null;
}

describe("Agent 的工具入口", () => {
  test("展示视频转笔记与未登录状态，点击配置只上抛 open-tool", async () => {
    setLoggedIn(false);
    vi.mocked(loadVideoToolState).mockClear();
    const wrapper = mount(ToolsSettings);
    expect(loadVideoToolState).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("视频转笔记");
    expect(wrapper.text()).toContain("未登录");

    await wrapper.get('[aria-label="配置视频转笔记"]').trigger("click");
    expect(wrapper.emitted("open-tool")).toEqual([["bilibili"]]);
    wrapper.unmount();
  });

  test("已登录时列表徽标显示已登录", () => {
    setLoggedIn(true);
    const wrapper = mount(ToolsSettings);
    expect(wrapper.text()).toContain("已登录");
    expect(wrapper.text()).not.toContain("未登录");
    wrapper.unmount();
  });
});
