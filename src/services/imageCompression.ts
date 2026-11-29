/** 压缩方案的一步：长边上限（像素）与编码质量。 */
export interface CompressionStep {
  maxEdge: number;
  quality: number;
}

/**
 * 默认压缩方案：先保清晰度缩尺寸，再降质量。
 *
 * 契约：截图里的文字要能看清，所以从 2048 长边 / 0.92 质量起步；
 * 仍超标才继续缩小，宁可分辨率低一点也不降到糊字。
 */
export const COMPRESSION_STEPS: readonly CompressionStep[] = [
  { maxEdge: 2048, quality: 0.92 },
  { maxEdge: 2048, quality: 0.8 },
  { maxEdge: 1600, quality: 0.9 },
  { maxEdge: 1600, quality: 0.75 },
  { maxEdge: 1280, quality: 0.85 },
  { maxEdge: 1024, quality: 0.8 },
  { maxEdge: 800, quality: 0.75 },
];

/** 把图片渲染成指定尺寸与质量的压缩结果；返回 null 表示当前环境不支持。 */
export type ImageRenderer = (file: File, step: CompressionStep) => Promise<Blob | null>;

/** 压缩选项：渲染器与方案可注入，便于测试与将来调整策略。 */
export interface CompressionOptions {
  render?: ImageRenderer;
  steps?: readonly CompressionStep[];
}

/** 字节数换算成兆字节，用于错误文案。 */
function megabytes(bytes: number): string {
  return String(Math.round(bytes / 1024 / 1024));
}

/** 按输出类型换扩展名，避免文件名与真实格式不一致。 */
function renameExtension(name: string, mimeType: string): string {
  const extension = mimeType === "image/webp" ? "webp" : mimeType === "image/png" ? "png" : "jpg";
  const base = name.replace(/\.[^.]+$/, "") || "粘贴图片";
  return `${base}.${extension}`;
}

/**
 * 用 canvas 缩放并重新编码：优先 WebP（同等体积更清晰），不支持时退回 JPEG。
 * 只在浏览器环境可用；没有 canvas 或解码能力时返回 null，由调用方按“无法压缩”处理。
 */
async function renderWithCanvas(file: File, step: CompressionStep): Promise<Blob | null> {
  if (typeof createImageBitmap !== "function" || typeof document === "undefined") {
    return null;
  }
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(1, step.maxEdge / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    for (const type of ["image/webp", "image/jpeg"]) {
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, type, step.quality));
      if (blob) return blob;
    }
    return null;
  } finally {
    bitmap.close?.();
  }
}

/**
 * 把图片压缩到预算以内。
 *
 * 契约：本来就不超标时原样返回，不做无谓的重编码；所有方案都不达标时抛错，
 * 错误文案里带预算（如 “5 MiB”），界面可以直接展示给用户。
 */
export async function compressImageToFit(
  file: File,
  limitBytes: number,
  options: CompressionOptions = {},
): Promise<File> {
  if (file.size <= limitBytes) return file;
  const render = options.render ?? renderWithCanvas;
  const steps = options.steps ?? COMPRESSION_STEPS;
  for (const step of steps) {
    // 单步失败（解码失败、格式不支持）不该中断整条方案，继续试下一档。
    const blob = await render(file, step).catch(() => null);
    if (!blob || !blob.size || blob.size > limitBytes) continue;
    return new File([blob], renameExtension(file.name, blob.type), { type: blob.type });
  }
  throw new Error(`图片压缩后仍超过 ${megabytes(limitBytes)} MiB，请截取更小的范围再粘贴`);
}
