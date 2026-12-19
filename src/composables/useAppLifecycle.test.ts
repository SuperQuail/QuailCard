import { defineComponent, h } from "vue";
import { mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { useAppLifecycle } from "./useAppLifecycle";
import { setPlatform } from "../services/platform";

const mocks = vi.hoisted(() => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: mocks.listen,
  TauriEvent: { WINDOW_SUSPENDED: "tauri://suspended", WINDOW_RESUMED: "tauri://resumed" },
}));

let hidden = false;
let hiddenDescriptor: PropertyDescriptor | undefined;
let clock = 100_000;

/** 挂载一个只调用生命周期组合函数的最小组件。 */
function harness(flushDrafts: () => Promise<void>, onForeground: (android: boolean) => void) {
  return mount(defineComponent({ setup() { useAppLifecycle({ flushDrafts, onForeground }); return () => h("div"); } }));
}

beforeEach(() => {
  mocks.listen.mockReset();
  mocks.listen.mockImplementation(async () => vi.fn());
  hiddenDescriptor = Object.getOwnPropertyDescriptor(Document.prototype, "hidden");
  hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  clock = 100_000;
  vi.spyOn(Date, "now").mockImplementation(() => clock);
  setPlatform("desktop");
});

afterEach(() => {
  vi.restoreAllMocks();
  setPlatform("desktop");
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  if (hiddenDescriptor) Object.defineProperty(Document.prototype, "hidden", hiddenDescriptor);
  else delete (document as unknown as { hidden?: unknown }).hidden;
});

describe("useAppLifecycle", () => {
  test("桌面 focus 仍按 5 秒节流触发原重扫入口，不挂 Android 额外监听", async () => {
    const flushDrafts = vi.fn().mockResolvedValue(undefined);
    const onForeground = vi.fn();
    const wrapper = harness(flushDrafts, onForeground);
    window.dispatchEvent(new Event("focus"));
    expect(onForeground).toHaveBeenCalledTimes(1);
    expect(onForeground).toHaveBeenLastCalledWith(false);
    window.dispatchEvent(new Event("focus"));
    expect(onForeground).toHaveBeenCalledTimes(1);
    clock += 5000;
    window.dispatchEvent(new Event("focus"));
    expect(onForeground).toHaveBeenCalledTimes(2);
    // 桌面上不在后台 flush，避免改变原行为。
    hidden = true;
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("blur"));
    expect(flushDrafts).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  test("Android hidden 落盘、visible 回前台、blur/pagehide 落盘，卸载后不再响应", async () => {
    setPlatform("android");
    const flushDrafts = vi.fn().mockResolvedValue(undefined);
    const onForeground = vi.fn();
    const wrapper = harness(flushDrafts, onForeground);
    hidden = true;
    document.dispatchEvent(new Event("visibilitychange"));
    expect(flushDrafts).toHaveBeenCalledTimes(1);
    expect(onForeground).not.toHaveBeenCalled();
    hidden = false;
    clock += 5000;
    document.dispatchEvent(new Event("visibilitychange"));
    expect(onForeground).toHaveBeenCalledTimes(1);
    expect(onForeground).toHaveBeenLastCalledWith(true);
    window.dispatchEvent(new Event("blur"));
    window.dispatchEvent(new Event("pagehide"));
    expect(flushDrafts).toHaveBeenCalledTimes(3);
    // 前后台快速切换时，focus 与 visibilitychange 共用 5 秒节流，不会重复 rescan。
    window.dispatchEvent(new Event("focus"));
    expect(onForeground).toHaveBeenCalledTimes(1);
    wrapper.unmount();
    window.dispatchEvent(new Event("blur"));
    expect(flushDrafts).toHaveBeenCalledTimes(3);
  });

  test("Android Tauri 生命周期监听 suspend/resume，卸载时退订", async () => {
    Object.defineProperty(window, "__TAURI_INTERNALS__", { configurable: true, value: {} });
    setPlatform("android");
    const unlisteners = [vi.fn(), vi.fn()];
    mocks.listen.mockImplementationOnce(async () => unlisteners[0]).mockImplementationOnce(async () => unlisteners[1]);
    const flushDrafts = vi.fn().mockResolvedValue(undefined);
    const onForeground = vi.fn();
    const wrapper = harness(flushDrafts, onForeground);
    // 动态 import 的 mock 解析比 flushPromises 晚一拍，用 waitFor 等注册完成。
    await vi.waitFor(() => expect(mocks.listen).toHaveBeenCalledTimes(2));
    expect(mocks.listen.mock.calls[0][0]).toBe("tauri://suspended");
    expect(mocks.listen.mock.calls[1][0]).toBe("tauri://resumed");
    const suspended = mocks.listen.mock.calls[0][1] as () => void;
    const resumed = mocks.listen.mock.calls[1][1] as () => void;
    suspended();
    expect(flushDrafts).toHaveBeenCalledTimes(1);
    clock += 5000;
    resumed();
    expect(onForeground).toHaveBeenCalledWith(true);
    wrapper.unmount();
    expect(unlisteners[0]).toHaveBeenCalled();
    expect(unlisteners[1]).toHaveBeenCalled();
  });
});
