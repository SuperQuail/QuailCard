import { beforeEach, describe, expect, test, vi } from "vitest";
import type { VideoLoginStatus, VideoSettings } from "../../domain/video";

// 隔离工具页状态加载，只替换后端命令边界与供应商依赖。
vi.mock("./providerStore", () => ({ activeProviderId: { value: "" } }));
vi.mock("../../api/video", () => ({
  loginStart: vi.fn(), loginStatus: vi.fn(), loginCancel: vi.fn(), logout: vi.fn(),
  getSettings: vi.fn(), saveSettings: vi.fn(), components: vi.fn(), models: vi.fn(),
  downloadStatus: vi.fn(), downloadModel: vi.fn(), cancelModel: vi.fn(), avatar: vi.fn(),
  probe: vi.fn(), history: vi.fn(), start: vi.fn(), status: vi.fn(), cancel: vi.fn(),
}));

/** 与后端默认值同形的视频设置，避免 store 读取到 undefined。 */
function settings(): VideoSettings {
  return {
    noteFolder: "视频笔记", asrModel: "small", asrEngine: "deepseek", asrEnabled: true,
    screenshotsEnabled: true, maxShots: 12, videoQuality: "auto", preferCodec: "avc",
    videoMaxDownloadMb: 300, shotMaxWidth: 1600, ffmpegPath: "", whisperPath: "",
    modelMirror: "", keepMediaDays: 7,
  };
}

const loggedIn: VideoLoginStatus = { state: "idle", message: "", image: "", loggedIn: true, name: "鹌鹑" };

/** 动态导入一份全新的 store 与 api 替身；可在导入 store 之前预置本地缓存。 */
async function freshStore(prepare?: () => void) {
  vi.resetModules();
  // 复用同一组 mock 函数时清掉上一个用例留下的调用记录。
  vi.clearAllMocks();
  if (prepare) prepare();
  const api = await import("../../api/video");
  vi.mocked(api.loginStatus).mockResolvedValue(loggedIn);
  vi.mocked(api.getSettings).mockResolvedValue(settings());
  vi.mocked(api.components).mockResolvedValue([]);
  vi.mocked(api.models).mockResolvedValue([]);
  vi.mocked(api.downloadStatus).mockResolvedValue({
    modelId: "", state: "idle", downloadedBytes: 0, totalBytes: null, bytesPerSecond: 0, error: null,
  });
  vi.mocked(api.avatar).mockResolvedValue("data:image/png;base64,FRESH");
  vi.mocked(api.logout).mockResolvedValue(undefined);
  const store = await import("./videoStore");
  return { api, store };
}

beforeEach(() => {
  localStorage.clear();
});

describe("工具页状态缓存", () => {
  test("首次进入加载设置、登录态与头像，之后进入不再重复请求", async () => {
    const { api, store } = await freshStore();
    await store.loadVideoToolState();
    expect(api.getSettings).toHaveBeenCalledTimes(1);
    expect(api.loginStatus).toHaveBeenCalledTimes(1);
    expect(api.avatar).toHaveBeenCalledTimes(1);
    expect(store.videoState.login?.loggedIn).toBe(true);
    expect(store.videoState.avatar).toBe("data:image/png;base64,FRESH");

    // 再次进入工具页（如重开设置覆盖层）直接复用缓存，不再发起任何请求。
    await store.loadVideoToolState();
    await store.loadVideoToolState();
    expect(api.getSettings).toHaveBeenCalledTimes(1);
    expect(api.loginStatus).toHaveBeenCalledTimes(1);
    expect(api.avatar).toHaveBeenCalledTimes(1);
    expect(JSON.parse(localStorage.getItem("quailcard.videoLogin") ?? "null")).toMatchObject({
      loggedIn: true, name: "鹌鹑", avatar: "data:image/png;base64,FRESH",
    });
  });

  test("本地缓存中的登录态与头像在进入页面前直接恢复，且不再请求头像", async () => {
    const { api, store } = await freshStore(() => {
      localStorage.setItem("quailcard.videoLogin", JSON.stringify({
        loggedIn: true, name: "鹌鹑", avatar: "data:image/png;base64,CACHED",
      }));
    });
    expect(store.videoState.login?.loggedIn).toBe(true);
    expect(store.videoState.login?.name).toBe("鹌鹑");
    expect(store.videoState.avatar).toBe("data:image/png;base64,CACHED");

    await store.loadVideoToolState();
    expect(api.loginStatus).toHaveBeenCalledTimes(1);
    // 登录态校验仍为已登录，头像已有缓存，不重新向后端请求。
    expect(api.avatar).not.toHaveBeenCalled();
    expect(store.videoState.avatar).toBe("data:image/png;base64,CACHED");
  });

  test("退出登录后清除本地缓存并清空头像", async () => {
    const { store } = await freshStore();
    await store.loadVideoToolState();
    expect(localStorage.getItem("quailcard.videoLogin")).not.toBeNull();

    await store.logout();
    expect(localStorage.getItem("quailcard.videoLogin")).toBeNull();
    expect(store.videoState.login?.loggedIn).toBe(false);
    expect(store.videoState.avatar).toBe("");
  });
});
