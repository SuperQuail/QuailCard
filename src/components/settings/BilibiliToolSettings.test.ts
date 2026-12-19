import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { beforeEach, describe, expect, test, vi } from "vitest";
import type { VideoDownloadStatus, VideoLoginStatus, VideoSettings } from "../../domain/video";
import {
  cancelModel, closeLogin, downloadModel, loadVideoToolState, logout, openLogin,
  refreshComponents, saveSettings, videoState,
} from "../../services/stores/videoStore";
import BilibiliLoginDialog from "../video/BilibiliLoginDialog.vue";
import ComponentPanel from "../video/ComponentPanel.vue";
import BilibiliToolSettings from "./BilibiliToolSettings.vue";

// 只替换 store 边界：组件面板与登录弹窗保持真实渲染，用来验证 props 传递与事件接线。
vi.mock("../../services/stores/videoStore", async () => {
  const { reactive } = await import("vue");
  return {
    videoState: reactive({
      settings: null, components: [], models: [], downloadingModel: "", downloadStatus: null,
      login: null, loginOpen: false, avatar: "", error: "", loading: false,
    }),
    loadVideoToolState: vi.fn(),
    saveSettings: vi.fn(),
    downloadModel: vi.fn(),
    cancelModel: vi.fn(),
    refreshComponents: vi.fn(),
    openLogin: vi.fn(),
    closeLogin: vi.fn(),
    logout: vi.fn(),
  };
});

/** 最小可用视频设置，字段与后端默认值同形，避免展示组件读到 undefined。 */
function settings(overrides: Partial<VideoSettings> = {}): VideoSettings {
  return {
    noteFolder: "视频笔记", asrModel: "small", asrEngine: "local_whisper", asrEnabled: true,
    screenshotsEnabled: false, maxShots: 10, videoQuality: "auto", preferCodec: "auto",
    videoMaxDownloadMb: 500, shotMaxWidth: 1280, ffmpegPath: "", whisperPath: "",
    modelMirror: "", keepMediaDays: 7, ...overrides,
  };
}

/** 登录态夹具，默认未登录。 */
function login(overrides: Partial<VideoLoginStatus> = {}): VideoLoginStatus {
  return { state: "idle", message: "", image: "", loggedIn: false, ...overrides };
}

/** 每个用例从「未登录 + 设置未就绪」的干净状态开始，避免响应式状态串场。 */
beforeEach(() => {
  vi.clearAllMocks();
  videoState.settings = null;
  videoState.components = [];
  videoState.models = [];
  videoState.downloadingModel = "";
  videoState.downloadStatus = null;
  videoState.login = null;
  videoState.loginOpen = false;
  videoState.avatar = "";
  videoState.error = "";
  videoState.loading = false;
});

describe("视频转笔记工具配置页", () => {
  test("挂载即补读设置与登录态，并把错误原文展示为告警", () => {
    videoState.error = "无法读取视频设置";
    videoState.loading = true;
    const wrapper = mount(BilibiliToolSettings);
    try {
      expect(loadVideoToolState).toHaveBeenCalledTimes(1);
      // 页面标题由工具页的返回栏提供，这里只渲染小节内容。
      expect(wrapper.find("h2").exists()).toBe(false);
      expect(wrapper.get('[role="alert"]').text()).toContain("无法读取视频设置");
      // 读取中保留提示行，加载结束由加载态自行收起。
      expect(wrapper.text()).toContain("正在读取配置…");
    } finally {
      wrapper.unmount();
    }
  });

  test("未登录时交出扫码登录入口", async () => {
    const wrapper = mount(BilibiliToolSettings);
    try {
      expect(wrapper.text()).toContain("B 站账号");
      expect(wrapper.find('[aria-label="退出 B 站登录"]').exists()).toBe(false);

      await wrapper.get('[aria-label="扫码登录 B 站"]').trigger("click");
      expect(openLogin).toHaveBeenCalledTimes(1);
      expect(logout).not.toHaveBeenCalled();
    } finally {
      wrapper.unmount();
    }
  });

  test("已登录时显示头像与昵称，缺头像退回占位并可退出登录", async () => {
    videoState.login = login({ state: "confirmed", loggedIn: true, name: "鹌鹑" });
    videoState.avatar = "data:image/png;base64,avatar";
    const wrapper = mount(BilibiliToolSettings);
    try {
      expect(wrapper.get("p.truncate").text()).toBe("鹌鹑");
      expect(wrapper.get("img").attributes("src")).toBe("data:image/png;base64,avatar");
      expect(wrapper.find('[aria-label="扫码登录 B 站"]').exists()).toBe(false);

      // 头像缺失时退回圆形占位，昵称为空时保留兜底文案。
      videoState.avatar = "";
      videoState.login = login({ loggedIn: true });
      await nextTick();
      expect(wrapper.find("img").exists()).toBe(false);
      expect(wrapper.get("p.truncate").text()).toBe("已登录");

      await wrapper.get('[aria-label="退出 B 站登录"]').trigger("click");
      expect(logout).toHaveBeenCalledTimes(1);
      expect(openLogin).not.toHaveBeenCalled();
    } finally {
      wrapper.unmount();
    }
  });

  test("设置补齐前显示占位，就绪后渲染组件面板并转发下载、保存、重检与取消", async () => {
    const wrapper = mount(BilibiliToolSettings);
    try {
      expect(wrapper.text()).not.toContain("组件与设置");
      expect(wrapper.text()).toContain("正在读取视频设置…");
      expect(wrapper.findComponent(ComponentPanel).exists()).toBe(false);

      videoState.settings = settings();
      videoState.models = [{ id: "small", label: "small", bytes: 466 * 1024 * 1024, status: "missing" }];
      await nextTick();
      expect(wrapper.findComponent(ComponentPanel).exists()).toBe(true);

      // 未下载模型提供下载入口，模型 id 原样上抛。
      await wrapper.findAll("button").find((button) => button.text() === "下载")!.trigger("click");
      expect(downloadModel).toHaveBeenCalledExactlyOnceWith("small");

      // 面板里的复选框改动转化为设置补丁。
      await wrapper.get("#video-screenshots-enabled").setValue(true);
      expect(saveSettings).toHaveBeenCalledExactlyOnceWith({ screenshotsEnabled: true });

      await wrapper.findAll("button").find((button) => button.text() === "重新检测")!.trigger("click");
      expect(refreshComponents).toHaveBeenCalledTimes(1);

      // 下载进行中显示取消入口，并用下载进度验证状态 props 已透传。
      const downloadStatus: VideoDownloadStatus = {
        modelId: "small", state: "downloading", downloadedBytes: 1024, totalBytes: 2048,
        bytesPerSecond: 512, error: null,
      };
      videoState.downloadingModel = "small";
      videoState.downloadStatus = downloadStatus;
      await nextTick();
      expect(wrapper.get('[role="status"]').text()).toContain("1KB");
      await wrapper.findAll("button").find((button) => button.text() === "取消下载")!.trigger("click");
      expect(cancelModel).toHaveBeenCalledTimes(1);
    } finally {
      wrapper.unmount();
    }
  });

  test("登录弹窗只在 loginOpen 时挂载，关闭与重试转交登录控制器", async () => {
    videoState.login = login({ state: "waiting", message: "请扫码", image: "qr" });
    const wrapper = mount(BilibiliToolSettings, { global: { stubs: { BilibiliLoginDialog: true } } });
    try {
      expect(wrapper.findComponent(BilibiliLoginDialog).exists()).toBe(false);

      videoState.loginOpen = true;
      await nextTick();
      const dialog = wrapper.findComponent(BilibiliLoginDialog);
      expect(dialog.exists()).toBe(true);
      // 二维码状态来自 store，弹窗不自行拉取。
      expect(dialog.props()).toEqual(expect.objectContaining({ login: videoState.login }));

      dialog.vm.$emit("close");
      dialog.vm.$emit("retry");
      expect(closeLogin).toHaveBeenCalledTimes(1);
      expect(openLogin).toHaveBeenCalledTimes(1);
    } finally {
      wrapper.unmount();
    }
  });
});
