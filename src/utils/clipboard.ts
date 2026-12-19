/**
 * 复制文本到系统剪贴板，返回是否成功。
 *
 * 优先用异步 Clipboard API；WebView 中它可能不存在或因权限/瞬态激活被拒绝，
 * 此时回退到临时 textarea + execCommand("copy")。所有复制入口都走这里，避免各自实现分叉。
 */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 权限拒绝或非安全上下文时继续走同步回退。
  }
  return copyTextFallback(text);
}

/** 临时 textarea 回退：必须在用户手势的同步调用栈里执行，结束后恢复焦点。 */
function copyTextFallback(text: string): boolean {
  if (typeof document === "undefined" || typeof document.execCommand !== "function") return false;
  const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.left = "-9999px";
  area.style.opacity = "0";
  document.body.appendChild(area);
  try {
    area.select();
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    area.remove();
    active?.focus({ preventScroll: true });
  }
}
