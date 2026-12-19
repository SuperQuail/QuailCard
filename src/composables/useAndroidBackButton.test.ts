import { defineComponent, h } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { useAndroidBackButton } from "./useAndroidBackButton";
import { setPlatform } from "../services/platform";

const mocks = vi.hoisted(() => ({ onBackButtonPress: vi.fn() }));
vi.mock("@tauri-apps/api/app", () => ({ onBackButtonPress: mocks.onBackButtonPress }));

/** 构造与 PluginListener 同形的注销句柄。 */
function fakeListener() {
  return { unregister: vi.fn().mockResolvedValue(undefined) };
}

/** 挂载调用返回键组合函数的最小组件。 */
function harness(handleBack: () => void) {
  return mount(defineComponent({ setup() { useAndroidBackButton(handleBack); return () => h("div"); } }));
}

beforeEach(() => {
  mocks.onBackButtonPress.mockReset();
  Object.defineProperty(window, "__TAURI_INTERNALS__", { configurable: true, value: {} });
  setPlatform("desktop");
});

afterEach(() => {
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  setPlatform("desktop");
});

describe("useAndroidBackButton", () => {
  test("isAndroid 变真后注册 onBackButtonPress，触发时调用处理器，卸载注销", async () => {
    const listener = fakeListener();
    mocks.onBackButtonPress.mockResolvedValue(listener);
    const handleBack = vi.fn();
    const wrapper = harness(handleBack);
    await flushPromises();
    expect(mocks.onBackButtonPress).not.toHaveBeenCalled();

    setPlatform("android");
    await flushPromises();
    expect(mocks.onBackButtonPress).toHaveBeenCalledTimes(1);
    const handler = mocks.onBackButtonPress.mock.calls[0][0] as (payload: { canGoBack: boolean }) => void;
    handler({ canGoBack: false });
    await flushPromises();
    expect(handleBack).toHaveBeenCalledTimes(1);

    wrapper.unmount();
    expect(listener.unregister).toHaveBeenCalledTimes(1);
  });

  test("桌面不注册返回键监听", async () => {
    const wrapper = harness(vi.fn());
    await flushPromises();
    expect(mocks.onBackButtonPress).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  test("卸载后异步注册结果才回来时立即注销，避免残留监听", async () => {
    let resolve!: (value: unknown) => void;
    mocks.onBackButtonPress.mockReturnValue(new Promise((done) => { resolve = done; }));
    const wrapper = harness(vi.fn());
    setPlatform("android");
    await flushPromises();
    expect(mocks.onBackButtonPress).toHaveBeenCalledTimes(1);
    wrapper.unmount();
    const listener = fakeListener();
    resolve(listener);
    await flushPromises();
    expect(listener.unregister).toHaveBeenCalledTimes(1);
  });
});
