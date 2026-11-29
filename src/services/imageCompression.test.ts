import { describe, expect, test, vi } from "vitest";
import { compressImageToFit, type CompressionStep } from "./imageCompression";

/** 构造一张超预算的图片文件；只有大小参与判定，内容无所谓。 */
function oversizePhoto(bytes: number): File {
  return new File([new Uint8Array(bytes)], "paste.png", { type: "image/png" });
}

/** 假渲染器：按调用次序返回指定大小的 WebP。 */
function rendererOf(...sizes: number[]) {
  const calls: CompressionStep[] = [];
  const render = vi.fn(async (_file: File, step: CompressionStep) => {
    const size = sizes[calls.length] ?? Number.MAX_SAFE_INTEGER;
    calls.push(step);
    return new Blob([new Uint8Array(size)], { type: "image/webp" });
  });
  return { render, calls };
}

describe("图片压缩", () => {
  test("已经在预算内的图片原样返回，不做无谓重编码", async () => {
    const file = oversizePhoto(10);
    const { render } = rendererOf(1);
    expect(await compressImageToFit(file, 1024, { render })).toBe(file);
    expect(render).not.toHaveBeenCalled();
  });

  test("第一档超标就继续降档，直到符合预算并换成对应扩展名", async () => {
    const file = oversizePhoto(2048);
    const { render, calls } = rendererOf(4096, 900);
    const result = await compressImageToFit(file, 1024, { render });
    expect(calls).toHaveLength(2);
    expect(result.name).toBe("paste.webp");
    expect(result.type).toBe("image/webp");
    expect(result.size).toBeLessThanOrEqual(1024);
  });

  test("解码失败的一档不影响后续档位", async () => {
    const file = oversizePhoto(2048);
    const render = vi.fn()
      .mockRejectedValueOnce(new Error("decode failed"))
      .mockResolvedValueOnce(new Blob([new Uint8Array(900)], { type: "image/png" }));
    const result = await compressImageToFit(file, 1024, { render });
    expect(result.name).toBe("paste.png");
    expect(result.size).toBe(900);
  });

  test("所有档位都不达标时报错，文案带上预算便于界面直接显示", async () => {
    const file = oversizePhoto(6 * 1024 * 1024);
    const { render } = rendererOf(6 * 1024 * 1024, 6 * 1024 * 1024);
    await expect(compressImageToFit(file, 5 * 1024 * 1024, { render })).rejects.toThrow("5 MiB");
  });
});
