import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, test, vi } from "vitest";
import { speakSelectedText, stopTextSpeech, type AudioLike } from "../services/textSpeech";
import TextSpeechPlayer from "./TextSpeechPlayer.vue";

/** 固定音频时长并手动派发事件，组件测试不依赖浏览器解码或真实 API。 */
function player() {
  const owner = Symbol();
  const wrapper = mount(TextSpeechPlayer, { props: { owner }, global: { stubs: { teleport: true } } });
  const audio: AudioLike[] = [];
  const synthesize = vi.fn(async (text: string) => text);
  /** 返回当前批次的完成信号，便于验证等待余文时已经结算。 */
  function start(text: string) {
    return speakSelectedText(text, {
      owner, synthesize,
      createAudio: () => {
        const item: AudioLike = {
          currentTime: 0, duration: 10, onended: null, onerror: null, play: vi.fn(), pause: vi.fn(),
        };
        audio.push(item);
        return item;
      },
    });
  }
  return { wrapper, audio, synthesize, start };
}

afterEach(() => stopTextSpeech());

test("显示中文原文和播放进度，暂停、调速、切段、重试与停止可操作", async () => {
  const { wrapper, audio, start, synthesize } = player();
  const task = start("你好。\n再见。");
  await flushPromises();
  expect(wrapper.get('[aria-label="当前段原文"]').text()).toBe("你好。");
  audio[0].currentTime = 5;
  audio[0].ontimeupdate?.();
  await flushPromises();
  expect(wrapper.get("progress").element).toHaveProperty("value", 0.25);
  await wrapper.get('[aria-label="暂停朗读"]').trigger("click");
  expect(audio[0].pause).toHaveBeenCalledOnce();
  await wrapper.get("select").setValue("1.5");
  await wrapper.get('[aria-label="继续朗读"]').trigger("click");
  expect(audio[0].play).toHaveBeenCalledTimes(2);
  await wrapper.get('[aria-label="下一段"]').trigger("click");
  await flushPromises();
  expect(audio[1].playbackRate).toBe(1.5);
  expect(wrapper.text()).toContain("再见。");
  audio[1].onerror?.();
  await task;
  await flushPromises();
  expect(wrapper.get('[role="alert"]').text()).toContain("朗读失败");
  await wrapper.get("button.ghost-btn").trigger("click");
  await flushPromises();
  expect(synthesize.mock.calls.flat()).toEqual(["你好。", "再见。", "再见。"]);
  await wrapper.get('[aria-label="上一段"]').trigger("click");
  await flushPromises();
  expect(wrapper.text()).toContain("你好。");
  await wrapper.get('[aria-label="停止朗读"]').trigger("click");
  expect(wrapper.find("section").exists()).toBe(false);
  wrapper.unmount();
});

test("首批只合成六千字，点击继续余文后才发送尾段", async () => {
  const { wrapper, audio, start, synthesize } = player();
  const first = "中".repeat(6000);
  const task = start(first + "尾段 End.");
  await flushPromises();
  expect(wrapper.text()).toContain("6,000");
  expect(wrapper.text()).not.toContain("继续余文");
  for (let i = 0; i < 7; i++) {
    audio[i].onended?.();
    await flushPromises();
  }
  await task;
  expect(synthesize.mock.calls.flat().join("")).toBe(first);
  expect(wrapper.text()).toContain("继续余文");
  await wrapper.get("button.ghost-btn").trigger("click");
  await flushPromises();
  expect(synthesize.mock.calls.flat().join("")).toBe(first + "尾段 End.");
  expect(wrapper.text()).toContain("尾段 End.");
  audio[7].onended?.();
  await flushPromises();
  expect(wrapper.find("section").exists()).toBe(false);
  wrapper.unmount();
});
