import { afterEach, describe, expect, test, vi } from "vitest";
import { copyText } from "./clipboard";

const originalClipboard = Object.getOwnPropertyDescriptor(Navigator.prototype, "clipboard");
const originalExecCommand = document.execCommand;

/** 设置 navigator.clipboard 的可控 stub。 */
function setClipboard(value: unknown): void {
  Object.defineProperty(navigator, "clipboard", { configurable: true, value });
}

afterEach(() => {
  if (originalClipboard) Object.defineProperty(Navigator.prototype, "clipboard", originalClipboard);
  else delete (navigator as unknown as { clipboard?: unknown }).clipboard;
  document.execCommand = originalExecCommand;
  vi.restoreAllMocks();
});

describe("copyText", () => {
  test("优先调用异步 Clipboard API", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    setClipboard({ writeText });
    await expect(copyText("hello")).resolves.toBe(true);
    expect(writeText).toHaveBeenCalledWith("hello");
  });

  test("Clipboard API 拒绝时回退 textarea + execCommand 并恢复焦点", async () => {
    const writeText = vi.fn().mockRejectedValue(new Error("denied"));
    setClipboard({ writeText });
    const execCommand = vi.fn().mockReturnValue(true);
    document.execCommand = execCommand as unknown as typeof document.execCommand;
    const input = document.createElement("button");
    document.body.appendChild(input);
    input.focus();
    await expect(copyText("fallback")).resolves.toBe(true);
    expect(execCommand).toHaveBeenCalledWith("copy");
    expect(document.activeElement).toBe(input);
    input.remove();
  });

  test("剪贴板不存在且回退失败返回 false", async () => {
    setClipboard(undefined);
    document.execCommand = vi.fn().mockReturnValue(false) as unknown as typeof document.execCommand;
    await expect(copyText("x")).resolves.toBe(false);
  });
});
