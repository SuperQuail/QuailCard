import { afterEach, describe, expect, it, vi } from "vitest";
import {
  pauseTextSpeech,
  resumeTextSpeech,
  speakSelectedText,
  stopTextSpeech,
  textSpeechState,
  type AudioLike,
} from "./textSpeech";

/** 创建可手工触发结束事件的可控音频桩。 */
function createFakeAudio() {
  const instances: Array<AudioLike & { ended(): void; paused: boolean }> = [];
  const createAudio = (): AudioLike => {
    const item = {
      currentTime: 0,
      paused: false,
      onended: null as (() => void) | null,
      onerror: null as (() => void) | null,
      play: vi.fn(() => {
        item.paused = false;
      }),
      pause: vi.fn(() => {
        item.paused = true;
      }),
      ended() {
        item.onended?.();
      },
    };
    instances.push(item);
    return item;
  };
  return { instances, createAudio };
}

describe("textSpeech", () => {
  afterEach(() => {
    stopTextSpeech();
  });

  it("自动分段播放并预取下一段，全部播完后回到 idle", async () => {
    const fake = createFakeAudio();
    const synthesize = vi.fn(async (chunk: string) => `data:audio/mpeg;base64,${chunk.length}`);
    const longText = `${"这是一段需要朗读的笔记内容。".repeat(80)}`;

    const task = speakSelectedText(longText, { synthesize, createAudio: fake.createAudio });
    await vi.waitFor(() => expect(fake.instances.length).toBe(1));

    expect(textSpeechState.value.status).toBe("playing");
    expect(textSpeechState.value.currentIndex).toBe(1);
    expect(textSpeechState.value.totalChunks).toBe(2);
    // 播放第 1 段期间已预取第 2 段。
    expect(synthesize).toHaveBeenCalledTimes(2);

    pauseTextSpeech();
    expect(textSpeechState.value.status).toBe("paused");
    await resumeTextSpeech();
    expect(textSpeechState.value.status).toBe("playing");

    fake.instances[0]!.ended();
    await vi.waitFor(() => expect(fake.instances.length).toBe(2));
    expect(textSpeechState.value.currentIndex).toBe(2);

    fake.instances[1]!.ended();
    await task;
    expect(textSpeechState.value.status).toBe("idle");
  });

  it("空清洗结果只给提示且不调用后端合成", async () => {
    const synthesize = vi.fn();
    const onNotice = vi.fn();
    await speakSelectedText("![pic](a.png) ^qc-1", { synthesize, onNotice });
    expect(synthesize).not.toHaveBeenCalled();
    expect(onNotice).toHaveBeenCalledWith("所选内容没有可朗读的文字");
  });

  it("后端报错时复位状态并上抛友好文案", async () => {
    const onError = vi.fn();
    const synthesize = vi.fn(async () => {
      throw { code: "ASR_PROVIDER_NOT_CONFIGURED", message: "未找到可用的 DeepSeek API Key" };
    });
    await speakSelectedText("测试朗读", { synthesize, onError });
    expect(textSpeechState.value.status).toBe("idle");
    expect(onError).toHaveBeenCalledWith("未找到可用的 DeepSeek API Key");
  });
});
