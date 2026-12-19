import { defineComponent, h, nextTick } from "vue";
import { mount } from "@vue/test-utils";
import { afterEach, describe, expect, test, vi } from "vitest";
import { computeVisualViewportMetrics, useVisualViewport } from "./useVisualViewport";
import { setPlatform } from "../services/platform";

/** 挂载一个只调用 useVisualViewport 的组件，返回 wrapper。 */
function harness() {
  return mount(defineComponent({ setup() { useVisualViewport(); return () => h("div"); } }));
}

/** 构造可观察的 fake VisualViewport；回调由测试手动触发。 */
function fakeViewport(height: number, offsetTop = 0) {
  const listeners = new Map<string, Set<() => void>>();
  const vv = {
    height, offsetTop, offsetLeft: 0, width: 360, scale: 1,
    addEventListener: vi.fn((type: string, fn: () => void) => { if (!listeners.has(type)) listeners.set(type, new Set()); listeners.get(type)!.add(fn); }),
    removeEventListener: vi.fn((type: string, fn: () => void) => listeners.get(type)?.delete(fn)),
  };
  return { vv: vv as unknown as VisualViewport, listeners };
}

afterEach(() => {
  vi.useRealTimers();
  setPlatform("desktop");
  delete (window as unknown as { visualViewport?: VisualViewport }).visualViewport;
  document.documentElement.className = "";
  document.documentElement.style.removeProperty("--qc-vv-height");
  document.documentElement.style.removeProperty("--qc-vv-top");
  document.documentElement.style.removeProperty("--qc-keyboard-inset");
});

describe("computeVisualViewportMetrics", () => {
  test("按 layout 高与视觉视口差计算键盘遮挡量并识别打开阈值", () => {
    expect(computeVisualViewportMetrics(800, 500, 0)).toEqual({ height: 500, top: 0, keyboardInset: 300, keyboardOpen: true });
    expect(computeVisualViewportMetrics(800, 790, 0).keyboardOpen).toBe(false);
    expect(computeVisualViewportMetrics(800, 500, 40).keyboardInset).toBe(260);
    expect(computeVisualViewportMetrics(800, 900, 0).keyboardInset).toBe(0);
  });
});

describe("useVisualViewport", () => {
  test("Android 下把视觉视口高度写入 CSS 变量，并随 resize 更新", async () => {
    vi.useFakeTimers();
    const { vv, listeners } = fakeViewport(500, 0);
    Object.defineProperty(window, "visualViewport", { configurable: true, value: vv });
    setPlatform("android");
    const wrapper = harness();
    const root = document.documentElement;
    expect(root.classList.contains("qc-android")).toBe(true);
    expect(root.style.getPropertyValue("--qc-vv-height")).toBe("500px");
    expect(root.style.getPropertyValue("--qc-keyboard-inset")).toBe(`${window.innerHeight - 500}px`);
    expect(root.classList.contains("qc-keyboard-open")).toBe(true);
    // 模拟键盘收起：高度恢复后 class 消失，变量跟着更新。
    (vv as unknown as { height: number }).height = 780;
    for (const fn of listeners.get("resize") ?? []) fn();
    vi.advanceTimersByTime(20);
    await nextTick();
    expect(root.style.getPropertyValue("--qc-vv-height")).toBe("780px");
    expect(root.classList.contains("qc-keyboard-open")).toBe(false);
    wrapper.unmount();
    expect(root.classList.contains("qc-android")).toBe(false);
    expect(root.style.getPropertyValue("--qc-vv-height")).toBe("");
  });

  test("桌面不写 CSS 变量，卸载时移除视觉视口监听", () => {
    const { vv } = fakeViewport(500);
    Object.defineProperty(window, "visualViewport", { configurable: true, value: vv });
    setPlatform("desktop");
    const wrapper = harness();
    expect(document.documentElement.classList.contains("qc-android")).toBe(false);
    expect(document.documentElement.style.getPropertyValue("--qc-vv-height")).toBe("");
    wrapper.unmount();
    expect((vv as unknown as { addEventListener: ReturnType<typeof vi.fn> }).addEventListener).not.toHaveBeenCalled();
  });

  test("Android 但没有 visualViewport 的旧 WebView 不抛错", () => {
    setPlatform("android");
    expect(() => harness().unmount()).not.toThrow();
    expect(document.documentElement.style.getPropertyValue("--qc-vv-height")).toBe("");
  });
});
