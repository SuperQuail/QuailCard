import { onBeforeUnmount, onMounted } from "vue";

/** 组件内局部浮层消费 Android 返回键的窗口事件名。 */
export const BACK_LAYER_EVENT = "quailcard:back-layer";

/**
 * 注册一个“返回键关闭当前局部浮层”的处理器。
 *
 * 组件在处理器里只关闭当前已经打开的一层并返回 true；若没有可关闭的层则返回 false，
 * 让后面的处理器继续处理。事件被 consume 后 dispatchBackLayer 返回 true，App 不再关闭工作区或退出。
 * 只有 Android 硬件返回键会派发这个事件；Esc 逻辑完全不受影响。
 */
export function useBackLayer(handler: () => boolean): void {
  /** 前一个处理器已消费时不再执行，避免同时关闭两层 UI。 */
  function handle(event: Event): void {
    if (event.defaultPrevented) return;
    if (handler()) event.preventDefault();
  }
  onMounted(() => window.addEventListener(BACK_LAYER_EVENT, handle));
  onBeforeUnmount(() => window.removeEventListener(BACK_LAYER_EVENT, handle));
}

/** 把 Android 返回键交给已挂载组件；true 表示某层浮层已经消费。 */
export function dispatchBackLayer(): boolean {
  const event = new CustomEvent(BACK_LAYER_EVENT, { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
}
