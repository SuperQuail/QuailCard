import { nextTick, onBeforeUnmount, ref, watch, type Ref } from "vue";

/** 仅在视图仍跟随且未选中文字时滚动，每次切换按会话恢复阅读位置。 */
export function useTranscriptScroll(container: Ref<HTMLElement | null>, sessionId: () => string | undefined, suspended: () => boolean) {
  const positions = new Map<string, number>();
  const follow = ref(true);
  const selecting = ref(false);
  let frame: number | null = null;
  let restoring = false;
  let previous = 0;

  /** 上滑即停，用户主动滚到末尾才重新开启自动跟随。 */
  function trackScroll(): void {
    const element = container.value;
    if (!element || restoring || selecting.value || suspended()) return;
    const { scrollTop, clientHeight, scrollHeight } = element;
    if (scrollTop < previous - 1) follow.value = false;
    else if (scrollHeight - scrollTop - clientHeight < 16) follow.value = true;
    previous = scrollTop;
  }
  /** 所有流式增量共享一个布局帧，排队期间也允许用户打断。 */
  function followOutput(): void {
    if (frame !== null || !follow.value || restoring || selecting.value || suspended()) return;
    frame = requestAnimationFrame(() => {
      frame = null;
      const element = container.value;
      if (!element || !follow.value || restoring || selecting.value || suspended()) return;
      const top = element.scrollHeight;
      if (element.scrollTo) element.scrollTo({ top });
      else element.scrollTop = top;
      previous = element.scrollTop;
    });
  }
  /** 底部按钮可以显式恢复已暂停的跟随。 */
  function jumpToEnd(): void { follow.value = true; followOutput(); }
  /** 目标会话渲染完成后再写入偏移，避免旧内容高度截断滚动值。 */
  watch(sessionId, async (current, old) => {
    if (old && container.value && !restoring) {
      if (follow.value) positions.delete(old);
      else positions.set(old, container.value.scrollTop);
    }
    restoring = true;
    selecting.value = false;
    const top = current ? positions.get(current) : undefined;
    follow.value = top === undefined;
    await nextTick();
    if (sessionId() !== current) return;
    restoring = false;
    const element = container.value;
    if (!element) return;
    element.scrollTop = top ?? element.scrollHeight;
    previous = element.scrollTop;
  }, { immediate: true, flush: "pre" });
  watch([selecting, suspended], () => { if (!selecting.value && !suspended()) followOutput(); });
  onBeforeUnmount(() => { if (frame !== null) cancelAnimationFrame(frame); });
  return { trackScroll, followOutput, jumpToEnd, follow, selecting };
}
