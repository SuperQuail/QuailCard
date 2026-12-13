import { afterEach, describe, expect, it, vi } from "vitest";
import {
  moveTextSpeech,
  retryTextSpeech,
  setTextSpeechRate,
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

  it("合成未结束也立即结算旧任务，旧页面卸载不影响新任务", async () => {
    const fake = createFakeAudio();
    const owner = Symbol();
    let resolve!: (src: string) => void;
    const pending = new Promise<string>((done) => { resolve = done; });
    const first = speakSelectedText("原文", { owner, synthesize: () => pending, createAudio: fake.createAudio });
    const second = speakSelectedText("新文", {
      owner: Symbol(), synthesize: async () => "new", createAudio: fake.createAudio,
    });
    await first;
    stopTextSpeech(owner);
    resolve("late");
    await pending;
    await Promise.resolve();
    expect(fake.instances).toHaveLength(1);
    expect(textSpeechState.value.currentText).toBe("新文");
    pauseTextSpeech();
    stopTextSpeech();
    await second;
    expect(fake.instances[0].onended).toBeNull();
    expect(fake.instances[0].paused).toBe(true);
  });

  it("预取失败只在进入该段时提示，重试不会从头播放", async () => {
    const fake = createFakeAudio();
    const synthesize = vi.fn().mockResolvedValueOnce("one").mockRejectedValueOnce(new Error("内部信息"))
      .mockResolvedValueOnce("two");
    const task = speakSelectedText("第一段\n第二段", { synthesize, createAudio: fake.createAudio });
    await vi.waitFor(() => expect(fake.instances).toHaveLength(1));
    expect(textSpeechState.value.status).toBe("playing");
    fake.instances[0].ended();
    await task;
    expect(textSpeechState.value).toMatchObject({ status: "error", currentIndex: 2 });
    expect(textSpeechState.value.error).not.toContain("内部信息");
    retryTextSpeech();
    await vi.waitFor(() => expect(fake.instances).toHaveLength(2));
    expect(synthesize.mock.calls.flat()).toEqual(["第一段", "第二段", "第二段"]);
    fake.instances[1].ended();
    expect(textSpeechState.value.status).toBe("idle");
  });

  it("切段后忽略过期事件，倍速随上一段和下一段生效", async () => {
    const fake = createFakeAudio();
    const task = speakSelectedText("甲\n乙", { synthesize: async (text) => text, createAudio: fake.createAudio });
    await vi.waitFor(() => expect(fake.instances).toHaveLength(1));
    const { onended, onerror } = fake.instances[0];
    setTextSpeechRate(1.5);
    moveTextSpeech(1);
    await vi.waitFor(() => expect(fake.instances).toHaveLength(2));
    onended?.();
    onerror?.();
    expect(textSpeechState.value.currentIndex).toBe(2);
    expect(fake.instances[0].paused).toBe(true);
    expect(fake.instances[1].playbackRate).toBe(1.5);
    moveTextSpeech(-1);
    await vi.waitFor(() => expect(fake.instances).toHaveLength(3));
    expect(fake.instances[2].playbackRate).toBe(1.5);
    stopTextSpeech();
    await task;
  });

  it("停止不等待 play，迟到的播放成功再次静音", async () => {
    const fake = createFakeAudio();
    const element = fake.createAudio();
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => { finish = resolve; });
    element.play = vi.fn(() => pending);
    const task = speakSelectedText("等待播放", { synthesize: async () => "data", createAudio: () => element });
    await vi.waitFor(() => expect(element.play).toHaveBeenCalled());
    stopTextSpeech();
    await task;
    finish();
    await pending;
    expect(element.pause).toHaveBeenCalledTimes(2);
    expect(textSpeechState.value.status).toBe("idle");
  });

  it("后端报错时保留当前段并上抛友好文案", async () => {
    const onError = vi.fn();
    const synthesize = vi.fn(async () => {
      throw { code: "ASR_PROVIDER_NOT_CONFIGURED", message: "未找到可用的 DeepSeek API Key" };
    });
    await speakSelectedText("测试朗读", { synthesize, onError });
    expect(textSpeechState.value.status).toBe("error");
    expect(onError).toHaveBeenCalledWith("未找到可用的 DeepSeek API Key");
  });
});
