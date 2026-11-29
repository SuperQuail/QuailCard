import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/** 只有包含这些语义排版标签的 HTML 才启用富文本转 Markdown，避免破坏纯文本或代码复制。 */
const RICH_TAG_SELECTOR = "h1,h2,h3,h4,h5,h6,strong,b,em,i,del,s,mark,a[href],ul,ol,blockquote,pre,code,table,hr";
const DROPPED_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "IFRAME", "OBJECT", "EMBED", "META", "LINK", "HEAD"]);

/** 校验链接协议，避免把 javascript: 等危险地址带入粘贴结果。 */
function safeHref(raw: string | null): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  return /^(?:https?:\/\/|mailto:)/i.test(trimmed) ? trimmed : null;
}

/** 递归把 DOM 节点转换为干净的 Markdown 文本，忽略脚本、样式与任意内联属性。 */
function serializeNode(node: Node, listDepth = 0): string {
  if (node.nodeType === Node.TEXT_NODE) {
    return (node.textContent ?? "").replace(/\u00a0/g, " ");
  }
  if (node.nodeType !== Node.ELEMENT_NODE) {
    return "";
  }
  const el = node as HTMLElement;
  const tag = el.tagName.toUpperCase();
  if (DROPPED_TAGS.has(tag)) return "";

  const children = (): string => Array.from(el.childNodes).map((child) => serializeNode(child, listDepth)).join("");

  if (/^H([1-6])$/.test(tag)) {
    const level = Number(tag[1]);
    const text = children().replace(/\s+/g, " ").trim();
    return text ? `\n\n${"#".repeat(level)} ${text}\n\n` : "";
  }
  switch (tag) {
    case "BR":
      return "\n";
    case "HR":
      return "\n\n---\n\n";
    case "P":
    case "DIV":
    case "SECTION":
    case "ARTICLE": {
      const inner = children().trim();
      return inner ? `\n\n${inner}\n\n` : "";
    }
    case "STRONG":
    case "B": {
      const inner = children().trim();
      return inner ? `**${inner}**` : "";
    }
    case "EM":
    case "I": {
      const inner = children().trim();
      return inner ? `*${inner}*` : "";
    }
    case "DEL":
    case "S":
    case "STRIKE": {
      const inner = children().trim();
      return inner ? `~~${inner}~~` : "";
    }
    case "MARK": {
      const inner = children().trim();
      return inner ? `==${inner}==` : "";
    }
    case "CODE": {
      if (el.parentElement?.tagName.toUpperCase() === "PRE") {
        return el.textContent ?? "";
      }
      const code = (el.textContent ?? "").replace(/\r?\n/g, " ").trim();
      if (!code) return "";
      const ticks = code.includes("`") ? "``" : "`";
      return `${ticks}${code}${ticks}`;
    }
    case "PRE": {
      const codeEl = el.querySelector("code");
      const langMatch = codeEl?.className.match(/language-([\w+-]+)/i);
      const lang = langMatch?.[1] ?? "";
      const body = (codeEl?.textContent ?? el.textContent ?? "").replace(/^\n+|\n+$/g, "");
      return body ? `\n\n\`\`\`${lang}\n${body}\n\`\`\`\n\n` : "";
    }
    case "A": {
      const text = children().replace(/\s+/g, " ").trim();
      const href = safeHref(el.getAttribute("href"));
      if (!text) return href ?? "";
      return href ? `[${text}](${href})` : text;
    }
    case "BLOCKQUOTE": {
      const inner = children().trim();
      if (!inner) return "";
      const quoted = inner.split("\n").map((line) => (line.trim() ? `> ${line}` : ">")).join("\n");
      return `\n\n${quoted}\n\n`;
    }
    case "UL":
    case "OL": {
      const ordered = tag === "OL";
      const items: string[] = [];
      let index = 1;
      for (const child of Array.from(el.children)) {
        if (child.tagName.toUpperCase() !== "LI") continue;
        const indent = "  ".repeat(listDepth);
        const prefix = ordered ? `${index++}. ` : "- ";
        const nestedParts: string[] = [];
        const inlineParts: string[] = [];
        for (const liChild of Array.from(child.childNodes)) {
          if (
            liChild.nodeType === Node.ELEMENT_NODE
            && ((liChild as HTMLElement).tagName.toUpperCase() === "UL"
              || (liChild as HTMLElement).tagName.toUpperCase() === "OL")
          ) {
            nestedParts.push(serializeNode(liChild, listDepth + 1).trimEnd());
          } else {
            inlineParts.push(serializeNode(liChild, listDepth));
          }
        }
        const firstLine = inlineParts.join("").replace(/\s+/g, " ").trim();
        const nested = nestedParts.filter(Boolean).join("\n");
        items.push(nested ? `${indent}${prefix}${firstLine}\n${nested}` : `${indent}${prefix}${firstLine}`);
      }
      const block = items.join("\n");
      return listDepth === 0 ? `\n\n${block}\n\n` : `\n${block}`;
    }
    case "TABLE": {
      const rows = Array.from(el.querySelectorAll("tr"))
        .map((tr) => Array.from(tr.children)
          .filter((cell) => cell.tagName.toUpperCase() === "TH" || cell.tagName.toUpperCase() === "TD")
          .map((cell) => serializeNode(cell).replace(/\s+/g, " ").replace(/\|/g, "\\|").trim()))
        .filter((cells) => cells.length > 0);
      if (rows.length === 0) return "";
      const cols = Math.max(...rows.map((row) => row.length));
      const pad = (row: string[]): string[] => Array.from({ length: cols }, (_, i) => row[i] ?? "");
      const header = pad(rows[0]!);
      const sep = Array.from({ length: cols }, () => "---");
      const body = rows.slice(1).map(pad);
      const lines = [header, sep, ...body].map((row) => `| ${row.join(" | ")} |`);
      return `\n\n${lines.join("\n")}\n\n`;
    }
    default:
      return children();
  }
}

/**
 * 将剪贴板里的网页 HTML 转为干净的 Markdown；
 * 若 HTML 不含富文本语义标签（例如从代码编辑器/记事本复制），返回 null 交还原生纯文本粘贴。
 */
export function htmlToMarkdown(html: string): string | null {
  if (!html.trim() || typeof DOMParser === "undefined") return null;
  const doc = new DOMParser().parseFromString(html, "text/html");
  if (!doc.body || !doc.body.querySelector(RICH_TAG_SELECTOR)) {
    return null;
  }
  const markdown = serializeNode(doc.body)
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  return markdown || null;
}

/**
 * 网页富文本粘贴自动转 Markdown 扩展。
 *
 * 契约：
 * - 含图片文件时返回 false 交给 imageTransferExtension；
 * - 选区粘贴纯 URL 时返回 false 交给 @codemirror/lang-markdown 的 pasteURLAsLink；
 * - 不含富文本语义标签时返回 false 保持原生纯文本粘贴。
 */
export function richHtmlPasteExtension(): Extension {
  return EditorView.domEventHandlers({
    paste(event, view) {
      if (view.state.readOnly) return false;
      const transfer = event.clipboardData;
      if (!transfer) return false;
      if (transfer.files && transfer.files.length > 0) return false;
      const plain = transfer.getData("text/plain").trim();
      const selection = view.state.selection.main;
      // 选中文字粘贴网址时交由 lang-markdown 包装成 [选区](url)。
      if (!selection.empty && /^https?:\/\/\S+$/i.test(plain)) return false;
      const html = transfer.getData("text/html");
      if (!html) return false;
      const converted = htmlToMarkdown(html);
      if (!converted) return false;
      event.preventDefault();
      view.dispatch({
        changes: { from: selection.from, to: selection.to, insert: converted },
        selection: { anchor: selection.from + converted.length },
        scrollIntoView: true,
      });
      return true;
    },
  });
}
