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

/** B 站配置页内部会调用后端 store，这里用桩隔离，只验证列表与配置页之间的切换。 */
const stubs = { BilibiliToolSettings: true };

/** 写入登录态：未登录时整个 login 置空，模拟后端尚未返回状态。 */
function setLoggedIn(loggedIn: boolean): void {
  videoState.login = loggedIn
    ? { state: "confirmed", message: "", image: "", loggedIn: true }
    : null;
}

describe("工具设置列表", () => {
  test("默认展示视频转笔记条目与未登录状态，可进入配置页并返回列表", async () => {
    setLoggedIn(false);
    vi.mocked(loadVideoToolState).mockClear();
    const wrapper = mount(ToolsSettings, { global: { stubs } });
    expect(loadVideoToolState).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain("视频转笔记");
    expect(wrapper.text()).toContain("未登录");
    expect(wrapper.find("bilibili-tool-settings-stub").exists()).toBe(false);

    await wrapper.get('[aria-label="配置视频转笔记"]').trigger("click");
    expect(wrapper.text()).toContain("工具 / 视频转笔记");
    expect(wrapper.find('[aria-label="返回工具"]').exists()).toBe(true);
    expect(wrapper.find("bilibili-tool-settings-stub").exists()).toBe(true);
    expect(wrapper.text()).not.toContain("未登录");

    await wrapper.get('[aria-label="返回工具"]').trigger("click");
    expect(wrapper.text()).toContain("未登录");
    expect(wrapper.find('[aria-label="返回工具"]').exists()).toBe(false);
    expect(wrapper.find("bilibili-tool-settings-stub").exists()).toBe(false);
    wrapper.unmount();
  });

  test("外部指定 openTool 为 bilibili 时直接进入配置页", () => {
    setLoggedIn(false);
    const wrapper = mount(ToolsSettings, { props: { openTool: "bilibili" }, global: { stubs } });
    expect(wrapper.find('[aria-label="返回工具"]').exists()).toBe(true);
    expect(wrapper.text()).toContain("工具 / 视频转笔记");
    expect(wrapper.find("bilibili-tool-settings-stub").exists()).toBe(true);
    wrapper.unmount();
  });

  test("已登录时列表徽标显示已登录", () => {
    setLoggedIn(true);
    const wrapper = mount(ToolsSettings, { global: { stubs } });
    expect(wrapper.text()).toContain("已登录");
    expect(wrapper.text()).not.toContain("未登录");
    wrapper.unmount();
  });
});
