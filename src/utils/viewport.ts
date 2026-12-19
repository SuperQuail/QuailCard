import { clampSelectionBarPosition, type BarOptions, type BarPlacement, type SelectionRect } from "../domain/textSelection";
import { clampImageMenuPosition } from "../domain/imageMenu";

/** visualViewport 的可见矩形；软键盘、缩放或滚动后可能小于/偏移于布局视口。 */
export interface VisualViewportRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * 读取当前视觉视口。优先使用 window.visualViewport（Android 键盘弹出时 layout viewport
 * 可能不变），不支持时退回 window.innerWidth/innerHeight，保持桌面行为完全一致。
 */
export function visualViewportRect(): VisualViewportRect {
  if (typeof window === "undefined") return { left: 0, top: 0, width: 0, height: 0 };
  const viewport = window.visualViewport;
  if (!viewport) return { left: 0, top: 0, width: window.innerWidth, height: window.innerHeight };
  return { left: viewport.offsetLeft ?? 0, top: viewport.offsetTop ?? 0, width: viewport.width, height: viewport.height };
}

/** 只取尺寸的快捷形式，供原本只接收 `{ width, height }` 的纯函数使用。 */
export function visualViewportSize(): { width: number; height: number } {
  const { width, height } = visualViewportRect();
  return { width, height };
}

/**
 * 把 layout viewport 的选区矩形换算到 visualViewport 再做原 clamp，
 * 最后加回偏移，得到可直接用于 position:fixed 的坐标；纯几何规则仍由 domain 持有。
 */
export function clampSelectionBarToViewport(rect: SelectionRect, options?: BarOptions): BarPlacement {
  const view = visualViewportRect();
  const local = { left: rect.left - view.left, right: rect.right - view.left, top: rect.top - view.top, bottom: rect.bottom - view.top };
  const placement = clampSelectionBarPosition(local, { width: view.width, height: view.height }, options);
  return { ...placement, x: placement.x + view.left, y: placement.y + view.top };
}

/** 把右键坐标按视觉视口夹取，键盘弹出时菜单不会跑到键盘下面。 */
export function clampImageMenuToViewport(x: number, y: number, size?: { width: number; height: number }): { x: number; y: number } {
  const view = visualViewportRect();
  const placement = clampImageMenuPosition(x - view.left, y - view.top, { width: view.width, height: view.height }, size);
  return { x: placement.x + view.left, y: placement.y + view.top };
}
