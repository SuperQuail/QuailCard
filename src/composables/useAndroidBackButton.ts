import { onBeforeUnmount, watch } from "vue";
import { onBackButtonPress } from "@tauri-apps/api/app";
import type { PluginListener } from "@tauri-apps/api/core";
import { isTauri } from "../api/backend";
import { isAndroid } from "../services/platform";

/**
 * 注册 Android 硬件返回键监听，把每一层 UI 的关闭决策交回壳层。
 *
 * 只能用 @tauri-apps/api/app 的 onBackButtonPress：它走 AppPlugin 的 plugin listener，
 * AppPlugin.hasListener 只看这里；用 @tauri-apps/api/event 的 listen 不会阻止默认退出。
 * isAndroid 初始为 false，initialize() 写入平台后 watch 才注册；桌面永不注册。
 */
export function useAndroidBackButton(handleBack: () => void | Promise<void>): void {
  let disposed = false;
  let epoch = 0;
  let listener: PluginListener | null = null;

  /** 注销当前监听；异步注册在途时用 epoch 防止过期注册残留。 */
  function unregister(): void {
    epoch += 1;
    const current = listener;
    listener = null;
    if (current) void current.unregister().catch(() => {});
  }

  /** 注册返回键监听；卸载或平台回退后到达的注册结果立即退订。 */
  async function register(): Promise<void> {
    const current = epoch;
    try {
      const registered = await onBackButtonPress(() => {
        void Promise.resolve().then(() => handleBack()).catch(() => {});
      });
      if (disposed || current !== epoch) {
        await registered.unregister().catch(() => {});
        return;
      }
      listener = registered;
    } catch {
      // 非 Android 或权限/插件不可用时保持系统默认返回行为，不阻塞主流程。
    }
  }

  watch(isAndroid, (android) => {
    unregister();
    if (android && isTauri()) void register();
  }, { immediate: true });

  onBeforeUnmount(() => {
    disposed = true;
    unregister();
  });
}
