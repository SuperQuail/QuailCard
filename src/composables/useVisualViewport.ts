import { onBeforeUnmount, watch } from "vue";
import { isAndroid } from "../services/platform";

/** 软键盘打开后仍差多少才能把内容全部露出的阈值：小的舍入差不算键盘。 */
export const KEYBOARD_OPEN_THRESHOLD = 80;

/** 视觉视口的纯计算结果，单独导出便于 jsdom 无 `visualViewport` 时做单测。 */
export interface VisualViewportMetrics {
  /** 可见区域高度（CSS px）。 */
  height: number;
  /** 可见区域相对布局视口的顶部偏移。 */
  top: number;
  /** 被软键盘遮住的高度；恒为非负数。 */
  keyboardInset: number;
  /** 是否达到键盘弹出的阈值。 */
  keyboardOpen: boolean;
}

/** 根据 layout 高度与 visualViewport 高度计算键盘遮挡量和是否打开键盘。 */
export function computeVisualViewportMetrics(layoutHeight: number, viewportHeight: number, viewportTop: number): VisualViewportMetrics {
  const keyboardInset = Math.max(0, Math.round(layoutHeight - viewportHeight - viewportTop));
  return { height: Math.max(0, Math.round(viewportHeight)), top: Math.max(0, Math.round(viewportTop)), keyboardInset, keyboardOpen: keyboardInset > KEYBOARD_OPEN_THRESHOLD };
}

/**
 * Android 软键盘适配：把 window.visualViewport 的可见高度/顶部偏移写成 CSS 变量。
 *
 * 只在 isAndroid 为真时运行：桌面完全不写变量，样式走 100dvh 的原有 fallback。
 * CSS 侧使用 --qc-vv-height 让主壳层和全屏弹层跟随键盘收高，并据 qc-keyboard-open
 * 决定是否让 .overlay-backdrop 可滚动；不碰 CodeMirror 自己的滚动模型。
 */
export function useVisualViewport(): void {
  let active = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let viewport: VisualViewport | null = null;

  /** 把当前视觉视口同步到根元素的 CSS 变量与 class。 */
  function sync(): void {
    if (!active || !viewport) return;
    // 双指缩放会缩小视觉视口，但不应改写应用布局高度；只处理缩放为 1 的滚动/键盘场景。
    if (typeof viewport.scale === "number" && Math.abs(viewport.scale - 1) > 0.01) return;
    const metrics = computeVisualViewportMetrics(window.innerHeight, viewport.height, viewport.offsetTop);
    const root = document.documentElement;
    root.style.setProperty("--qc-vv-height", `${metrics.height}px`);
    root.style.setProperty("--qc-vv-top", `${metrics.top}px`);
    root.style.setProperty("--qc-keyboard-inset", `${metrics.keyboardInset}px`);
    root.classList.toggle("qc-keyboard-open", metrics.keyboardOpen);
  }

  /** 合并同一帧内的连续 resize/scroll，避免键盘动画期间频繁写样式。 */
  function schedule(): void {
    if (timer !== null) return;
    timer = setTimeout(() => { timer = null; sync(); }, 16);
  }

  /** 绑定视觉视口与窗口事件；不支持 visualViewport 的旧 WebView 不启用。 */
  function attach(): void {
    const vv = window.visualViewport;
    if (!vv) return;
    active = true;
    viewport = vv;
    document.documentElement.classList.add("qc-android");
    vv.addEventListener("resize", schedule);
    vv.addEventListener("scroll", schedule);
    window.addEventListener("resize", schedule);
    window.addEventListener("orientationchange", schedule);
    sync();
  }

  /** 卸载时还原所有全局副作用，避免退出 Android Vault 后残留变量影响桌面样式。 */
  function detach(): void {
    if (timer !== null) { clearTimeout(timer); timer = null; }
    if (viewport) {
      viewport.removeEventListener("resize", schedule);
      viewport.removeEventListener("scroll", schedule);
      viewport = null;
    }
    window.removeEventListener("resize", schedule);
    window.removeEventListener("orientationchange", schedule);
    active = false;
    const root = document.documentElement;
    root.classList.remove("qc-android", "qc-keyboard-open");
    root.style.removeProperty("--qc-vv-height");
    root.style.removeProperty("--qc-vv-top");
    root.style.removeProperty("--qc-keyboard-inset");
  }

  watch(isAndroid, (android) => {
    if (android) attach();
    else detach();
  }, { immediate: true });

  onBeforeUnmount(detach);
}
