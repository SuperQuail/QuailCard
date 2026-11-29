import { describe, expect, test, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import { ref } from "vue";
import VoiceInputBar from "./VoiceInputBar.vue";

const startMock = vi.fn();
const stopMock = vi.fn();
const cancelMock = vi.fn();
const recordingRef = ref(false);
const transcribingRef = ref(false);
const elapsedRef = ref(0);
const warningRef = ref(false);
const errorRef = ref("");

vi.mock("../../composables/useVoiceRecorder", () => ({
  useVoiceRecorder: () => ({
    recording: recordingRef,
    transcribing: transcribingRef,
    elapsedSeconds: elapsedRef,
    warningNearLimit: warningRef,
    levels: ref(Array.from({ length: 12 }, () => 0.4)),
    errorMessage: errorRef,
    start: startMock,
    stop: stopMock,
    cancel: cancelMock,
  }),
}));

describe("语音口述输入条 VoiceInputBar", () => {
  test("点击语音口述触发录音，录音态显示波形、计时、120s 续录提醒与完成按钮", async () => {
    recordingRef.value = false;
    transcribingRef.value = false;
    elapsedRef.value = 0;
    warningRef.value = false;
    errorRef.value = "";
    startMock.mockClear();
    stopMock.mockClear();

    const wrapper = mount(VoiceInputBar, { props: { disabled: false } });
    await wrapper.get('button[aria-label="语音口述作答"]').trigger("click");
    expect(startMock).toHaveBeenCalledTimes(1);

    recordingRef.value = true;
    elapsedRef.value = 112;
    warningRef.value = true;
    await flushPromises();

    expect(wrapper.find('[aria-label="实时音量波形"]').exists()).toBe(true);
    expect(wrapper.text()).toContain("1:52 / 2:00");
    expect(wrapper.text()).toContain("自动切段转写并续录");

    await wrapper.get('button[aria-label="结束录音并转写"]').trigger("click");
    expect(stopMock).toHaveBeenCalledTimes(1);
  });
});
