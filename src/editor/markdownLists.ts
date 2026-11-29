import { syntaxTree } from "@codemirror/language";
import type { EditorState, Range } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { LIST_BULLETS } from "../markdown/model";
import { focusSourceOnClick } from "./sourceOnClick";
import { readingMode, readingModeChanged, sourceSelectionTouches } from "./readingMode";

/** 一个待替换的列表标记。 */
export interface ListGlyph {
  from: number;
  to: number;
  text: string;
}

/** 判断标记是否为任务复选框。 */
function isTaskGlyph(text: string): boolean {
  return text === "☐" || text === "☑";
}

/**
 * 收集无序列表圆点与任务勾选框；有序列表保留序号，不参与替换。
 * 任务项由勾选框表示，因此不再额外画圆点，与显示侧保持一致。
 */
export function collectListGlyphs(state: EditorState): ListGlyph[] {
  const glyphs: ListGlyph[] = [];
  syntaxTree(state).iterate({
    enter(node) {
      if (node.name === "TaskMarker") {
        const checked = state.doc.sliceString(node.from + 1, node.from + 2) !== " ";
        glyphs.push({ from: node.from, to: node.to, text: checked ? "☑" : "☐" });
        return;
      }
      if (node.name !== "ListMark") return;
      const item = node.node.parent;
      if (!item || item.name !== "ListItem" || item.parent?.name !== "BulletList" || item.getChild("Task")) return;
      let depth = 0;
      for (let outer = item.parent.parent; outer; outer = outer.parent) {
        if (outer.name === "ListItem") depth++;
      }
      glyphs.push({ from: node.from, to: node.to, text: LIST_BULLETS[Math.min(depth, LIST_BULLETS.length - 1)] });
    },
  });
  return glyphs;
}

/** 列表标记 Widget：圆点点击回源码；任务复选框点击直接切换 `[ ]` / `[x]`。 */
class ListGlyphWidget extends WidgetType {
  /** 保留源码位置快照，确保预览与编辑入口指向同一内容。 */
  constructor(private readonly glyph: ListGlyph) { super(); }

  /** 位置变化必须重建，阅读权限由点击时的最新状态决定。 */
  eq(other: ListGlyphWidget): boolean {
    return other.glyph.from === this.glyph.from && other.glyph.text === this.glyph.text;
  }

  /** 复用既有主题结构；任务复选框在编辑态单击直接翻转状态，保持可撤销。 */
  toDOM(view: EditorView): HTMLElement {
    const span = document.createElement("span");
    const task = isTaskGlyph(this.glyph.text);
    span.className = task
      ? `qc-bullet qc-task-box${this.glyph.text === "☑" ? " is-checked" : ""}`
      : "qc-bullet";
    span.textContent = this.glyph.text;
    if (task) {
      span.setAttribute("role", "checkbox");
      span.setAttribute("aria-checked", String(this.glyph.text === "☑"));
      span.title = this.glyph.text === "☑" ? "取消完成" : "标记完成";
      span.addEventListener("mousedown", (event) => {
        // 阻止编辑器在按下瞬间把选区移进 [ ] 触发源码展开，确保紧随的 click 完成勾选翻转。
        if (event.button === 0 && !view.state.facet(readingMode) && !view.state.readOnly) {
          event.preventDefault();
          event.stopPropagation();
        }
      });
      span.addEventListener("click", (event) => {
        if (view.state.facet(readingMode) || view.state.readOnly) return;
        event.preventDefault();
        event.stopPropagation();
        const current = view.state.doc.sliceString(this.glyph.from + 1, this.glyph.from + 2);
        const nextChar = current === " " ? "x" : " ";
        view.dispatch({
          changes: { from: this.glyph.from + 1, to: this.glyph.from + 2, insert: nextChar },
        });
        view.focus();
      });
    } else {
      focusSourceOnClick(span, view, () => this.glyph.from);
    }
    return span;
  }

  /** 点击由控件自身处理，编辑器不再把它当作光标定位的一部分。 */
  ignoreEvent(): boolean { return true; }
}

/**
 * 列表标记插件。
 * 只有选区贴到标记本身时才显示源码，因此列表在编辑状态下也保持列表外观，
 * 任务复选框支持直接点击勾选，已完成项同时淡化文字。
 */
export const markdownListGlyphs = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;

    /** 初次挂载时也遵守当前模式，不依赖后续选区事务。 */
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }

    /** 模式重配没有选区变化，也必须刷新预览装饰。 */
    update(update: ViewUpdate): void {
      if (update.docChanged || update.selectionSet || update.viewportChanged
        || readingModeChanged(update.startState, update.state)) {
        this.decorations = this.build(update.view);
      }
    }

    /** 只替换未被选区碰到的标记，并给已勾选任务行挂弱化样式。 */
    build(view: EditorView): DecorationSet {
      const ranges: Range<Decoration>[] = [];
      for (const glyph of collectListGlyphs(view.state)) {
        if (glyph.text === "☑") {
          const line = view.state.doc.lineAt(glyph.from);
          ranges.push(Decoration.line({ class: "qc-task-done" }).range(line.from));
        }
        const active = sourceSelectionTouches(view.state, glyph.from, glyph.to);
        if (!active) {
          ranges.push(Decoration.replace({ widget: new ListGlyphWidget(glyph) }).range(glyph.from, glyph.to));
        }
      }
      return Decoration.set(ranges, true);
    }
  },
  { decorations: (plugin) => plugin.decorations },
);
