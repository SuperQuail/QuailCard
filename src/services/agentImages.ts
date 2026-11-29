import type { AgentImage } from "../domain/agent";
import { compressImageToFit } from "./imageCompression";

/** 单张图片预算：超过就先压缩，压不下来才拒绝。 */
const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
/** 一次发送的图片总量预算。 */
const MAX_TOTAL_BYTES = 15 * 1024 * 1024;
/** 一次最多发送的图片数。 */
const MAX_IMAGES = 4;
/** 模型可以直接读取的图片类型。 */
const SUPPORTED_TYPES = ["image/png", "image/jpeg", "image/webp"];

/** 读取选项：压缩实现可注入，便于测试压缩分支而不依赖 canvas。 */
export interface ReadImageOptions {
  compress?: (file: File) => Promise<File>;
}

/** 只消费剪贴板中的真实图片文件，普通文字粘贴继续由输入框处理。 */
export function clipboardImages(data: DataTransfer | null): File[] {
  if (!data) return [];
  const files = Array.from(data.files ?? []).filter(file => file.type.startsWith("image/"));
  if (files.length) return files;
  return Array.from(data.items ?? []).filter(item => item.kind === "file" && item.type.startsWith("image/"))
    .map(item => item.getAsFile()).filter((file): file is File => !!file);
}

/**
 * 先完成整批预算校验再读取，失败不应留下半批附件。
 * 超过单张预算的图片先压缩：截图动辄七八兆，直接拒绝比压缩更难用。
 */
export async function readAgentImages(
  files: File[],
  existing: AgentImage[],
  options: ReadImageOptions = {},
): Promise<AgentImage[]> {
  if (files.length + existing.length > MAX_IMAGES) throw new Error("一次最多发送 4 张图片");
  const compress = options.compress ?? ((file: File) => compressImageToFit(file, MAX_IMAGE_BYTES));
  let total = existing.reduce((size, image) => size + Math.floor(image.dataBase64.length * 3 / 4), 0);
  const prepared: File[] = [];
  for (const file of files) {
    if (!SUPPORTED_TYPES.includes(file.type)) throw new Error("仅支持 PNG、JPG 和 WebP 图片");
    if (!file.size) throw new Error("图片内容为空，请重新粘贴");
    const ready = file.size > MAX_IMAGE_BYTES ? await compress(file) : file;
    if (ready.size > MAX_IMAGE_BYTES) throw new Error("单张图片压缩后仍超过 5 MiB，请截取更小的范围再粘贴");
    total += ready.size;
    prepared.push(ready);
  }
  if (total > MAX_TOTAL_BYTES) throw new Error("图片总大小不能超过 15 MiB");
  return Promise.all(prepared.map(readImage));
}

/** 浏览器读取剪贴板文件，不访问桌面文件系统或上传到外部服务。 */
function readImage(file: File): Promise<AgentImage> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("读取粘贴图片失败，请重试"));
    reader.onabort = () => reject(new Error("图片读取已取消"));
    reader.onload = () => resolve({ name: file.name || "粘贴图片.png", mimeType: file.type, dataBase64: String(reader.result).split(",")[1] });
    reader.readAsDataURL(file);
  });
}
