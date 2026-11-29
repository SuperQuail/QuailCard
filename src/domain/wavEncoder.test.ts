import { describe, expect, test } from "vitest";
import { concatFloat32, downsampleToPcm16, encodePcm16Wav, uint8ArrayToBase64 } from "./wavEncoder";

describe("PCM16 WAV 编码器", () => {
  test("48kHz 音频下采样至 16kHz 并生成合法 RIFF/WAVE 头", () => {
    const samples = new Float32Array(4800);
    for (let i = 0; i < samples.length; i += 1) {
      samples[i] = Math.sin((2 * Math.PI * 440 * i) / 48000) * 0.5;
    }
    const pcm = downsampleToPcm16(samples, 48000, 16000);
    expect(pcm.length).toBe(1600);

    const wav = encodePcm16Wav(pcm, 16000);
    expect(wav.byteLength).toBe(44 + 1600 * 2);
    expect(String.fromCharCode(wav[0], wav[1], wav[2], wav[3])).toBe("RIFF");
    expect(String.fromCharCode(wav[8], wav[9], wav[10], wav[11])).toBe("WAVE");
    const view = new DataView(wav.buffer);
    expect(view.getUint16(22, true)).toBe(1); // mono
    expect(view.getUint32(24, true)).toBe(16000); // sample rate
    expect(view.getUint16(34, true)).toBe(16); // 16-bit
    expect(view.getUint32(40, true)).toBe(3200); // data bytes

    const b64 = uint8ArrayToBase64(wav);
    expect(b64.startsWith("UklGR")).toBe(true); // "RIFF" in base64
  });

  test("合并缓冲并钳制越界采样值防止整型溢出", () => {
    const merged = concatFloat32([new Float32Array([-2.5, 0]), new Float32Array([1.8])]);
    const pcm = downsampleToPcm16(merged, 16000, 16000);
    expect(Array.from(pcm)).toEqual([-32768, 0, 32767]);
  });
});
