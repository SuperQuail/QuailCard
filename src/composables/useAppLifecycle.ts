import { onBeforeUnmount, watch } from "vue";
import { isTauri } from "../api/backend";
import { isAndroid } from "../services/platform";

/** 回前台重扫的节流窗口：现有桌面 focus 行为保持不变。 */
const FOREGROUND_THROTTLE_MS = 5000;

/** Android 生命周期接线所需的回调：都只做编排，不在这里碰 store。 */
export interface AppLifecycleOptions {
  /** 切后台 / 失焦时落盘全部未保存草稿；错误由调用方或这里吞掉，不能丢内存状态。 */
  flushDrafts: () => Promise<unknown> | void;
  /** 回前台：桌面传入 false，Android 传入 true，供调用方追加 MCP / 卡片刷新。 */
  onForeground: (android: boolean) => void;
}

/**
 * 统一窗口生命周期：focus（桌面原有行为）、Android 的 visibilitychange / blur / pagehide，
 * 以及 Tauri 的 tauri://suspended / tauri://resumed。
 *
 * 契约：
 * - 回前台统一走 5 秒节流，避免 Android 同时来的 focus、visibility、resumed 重复重扫；
 * - 切后台只 flush，不重扫、不清空状态；flush 的错误被吞掉，草稿仍保留在 notePersistence.states；
 * - Android 额外监听随 isAndroid 变化注册/注销；桌面只保留原来的 window focus 监听；
 * - 卸载时注销全部 window/document/Tauri 监听。
 */
export function useAppLifecycle(options: AppLifecycleOptions): void {
  let lastForegroundAt = 0;
  let dispose: (() => void) | null = null;
  let tauriEpoch = 0;
  let tauriCleanup: (() => void) | null = null;

  /** 落盘全部草稿；失败保留 notePersistence 里的草稿状态，稍后再重试。 */
  function flushDrafts(): void {
    try {
      void Promise.resolve(options.flushDrafts()).catch(() => {});
    } catch {
      // 同步抛出同样不能中断生命周期回调；草稿仍在内存。
    }
  }

  /** 回前台（节流后）把平台传给调用方，Android 可追加 MCP 状态与卡片重载。 */
  function foreground(): void {
    const now = Date.now();
    if (now - lastForegroundAt < FOREGROUND_THROTTLE_MS) return;
    lastForegroundAt = now;
    options.onForeground(isAndroid.value);
  }

  /** visibilitychange：隐藏时 flush，可见时按前台的节流重扫。 */
  function handleVisibilityChange(): void {
    if (document.hidden) flushDrafts();
    else foreground();
  }

  /**
   * 注册 Tauri 的 Android 生命周期事件：tao 把 Activity 的 suspend/resume 映射为
   * WindowEvent，再由 Tauri 发成窗口事件；与 visibilitychange 一起到达时节流保证只扫一次。
   */
  function attachTauriLifecycle(): () => void {
    const epoch = ++tauriEpoch;
    let disposed = false;
    void import("@tauri-apps/api/event").then(async ({ listen, TauriEvent }) => {
      const offs: Array<() => void> = [];
      try {
        offs.push(await listen(TauriEvent.WINDOW_SUSPENDED, flushDrafts));
        offs.push(await listen(TauriEvent.WINDOW_RESUMED, foreground));
      } catch {
        offs.forEach((off) => off());
        return;
      }
      // 事件订阅是异步的：期间可能已卸载或 isAndroid 回退，必须立刻退订。
      if (disposed || epoch !== tauriEpoch) {
        offs.forEach((off) => off());
        return;
      }
      tauriCleanup = () => offs.forEach((off) => off());
    }).catch(() => {});
    return () => {
      disposed = true;
      tauriEpoch += 1;
      tauriCleanup?.();
      tauriCleanup = null;
    };
  }

  /** 按平台挂载监听：始终保留 window focus；Android 再追加后台/移动端生命周期。 */
  function attach(android: boolean): () => void {
    window.addEventListener("focus", foreground);
    if (!android) {
      return () => { window.removeEventListener("focus", foreground); };
    }
    document.addEventListener("visibilitychange", handleVisibilityChange);
    window.addEventListener("blur", flushDrafts);
    window.addEventListener("pagehide", flushDrafts);
    const detachTauri = isTauri() ? attachTauriLifecycle() : () => {};
    return () => {
      window.removeEventListener("focus", foreground);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
      window.removeEventListener("blur", flushDrafts);
      window.removeEventListener("pagehide", flushDrafts);
      detachTauri();
    };
  }

  watch(isAndroid, (android) => {
    dispose?.();
    dispose = attach(android);
  }, { immediate: true });

  onBeforeUnmount(() => {
    dispose?.();
    dispose = null;
  });
}
