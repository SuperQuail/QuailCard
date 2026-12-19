import { afterEach, describe, expect, test } from "vitest";
import { clampImageMenuToViewport, clampSelectionBarToViewport, visualViewportRect, visualViewportSize } from "./viewport";

/** 暂时替换 window.visualViewport，返回恢复函数。 */
function stubViewport(value: Partial<VisualViewport> | undefined): () => void {
  const target = window as unknown as { visualViewport?: VisualViewport };
  const previous = Object.getOwnPropertyDescriptor(target, "visualViewport");
  Object.defineProperty(target, "visualViewport", { configurable: true, value });
  return () => {
    if (previous) Object.defineProperty(target, "visualViewport", previous);
    else delete target.visualViewport;
  };
}

afterEach(() => { delete (window as unknown as { visualViewport?: unknown }).visualViewport; });

describe("visualViewport helpers", () => {
  test("没有 visualViewport 时退回 window.innerWidth/innerHeight", () => {
    expect(visualViewportRect()).toEqual({ left: 0, top: 0, width: window.innerWidth, height: window.innerHeight });
    expect(visualViewportSize()).toEqual({ width: window.innerWidth, height: window.innerHeight });
  });

  test("有视觉视口偏移与缩小时返回视觉视口矩形", () => {
    const restore = stubViewport({ offsetLeft: 5, offsetTop: 40, width: 300, height: 500 } as VisualViewport);
    expect(visualViewportRect()).toEqual({ left: 5, top: 40, width: 300, height: 500 });
    restore();
  });

  test("划词浮条按视觉视口夹取并把偏移加回 fixed 坐标", () => {
    const restore = stubViewport({ offsetLeft: 10, offsetTop: 100, width: 300, height: 400 } as VisualViewport);
    // 选区贴右侧/下方：夹取后仍必须落在视觉视口内（加回偏移后的坐标）。
    const placement = clampSelectionBarToViewport({ left: 280, right: 320, top: 480, bottom: 500 });
    expect(placement.x + 120).toBeLessThanOrEqual(10 + 300);
    expect(placement.y).toBeLessThanOrEqual(100 + 400);
    expect(placement.x).toBeGreaterThanOrEqual(10);
    expect(placement.y).toBeGreaterThanOrEqual(100);
    restore();
  });

  test("右键菜单按视觉视口夹取；键盘使其变小时不会落到键盘下面", () => {
    const restore = stubViewport({ offsetLeft: 0, offsetTop: 0, width: 360, height: 300 } as VisualViewport);
    const pos = clampImageMenuToViewport(350, 299);
    expect(pos.x).toBeLessThanOrEqual(360 - 150);
    expect(pos.y).toBeLessThanOrEqual(300 - 118);
    restore();
  });
});
