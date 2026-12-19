import { mount } from "@vue/test-utils";
import { nextTick } from "vue";
import { afterEach, describe, expect, test } from "vitest";
import FileTree from "./FileTree.vue";
import type { NoteSummary } from "../domain/types";
import { setPlatform } from "../services/platform";

const mounted: ReturnType<typeof mount>[] = [];

afterEach(() => {
  for (const wrapper of mounted.splice(0)) wrapper.unmount();
  document.body.innerHTML = "";
  setPlatform("desktop");
});

/** 构造最小笔记摘要。 */
function note(path: string): NoteSummary {
  return { path, title: path.split("/").pop()?.replace(/\.md$/, "") ?? path, tagsJson: "[]", aliases: [], cardCount: 0, dueCount: 0, mtime: 1 };
}

/** 挂到 document 上并记录，保证 Teleport 菜单与全局事件可测。 */
function mountTree(props: { notes: NoteSummary[]; folderNames: string[]; activeNotePath: string | null; dueCount: number }) {
  const wrapper = mount(FileTree, { props, attachTo: document.body });
  mounted.push(wrapper);
  return wrapper;
}

/** 在 document 的 Teleport 内容里按按钮文字查找。 */
function bodyButton(label: string): HTMLButtonElement {
  const button = [...document.body.querySelectorAll("button")].find((item) => item.textContent?.trim() === label);
  if (!button) throw new Error(`未找到按钮 ${label}`);
  return button;
}

/** 只在「移动到文件夹」弹窗内找目录按钮，避免命中同名的文件树行。 */
function moveDialogButton(label: string): HTMLButtonElement {
  const dialog = document.body.querySelector('[aria-label="移动到文件夹"]');
  if (!dialog) throw new Error("未打开移动到弹窗");
  const button = [...dialog.querySelectorAll("button")].find((item) => item.textContent?.trim() === label) as HTMLButtonElement | undefined;
  if (!button) throw new Error(`弹窗内未找到目录 ${label}`);
  return button;
}

/** 派发触屏指针事件。 */
async function touchPointer(element: EventTarget, type: string, init: PointerEventInit = {}): Promise<void> {
  element.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, pointerType: "touch", ...init }));
  await nextTick();
}

describe("FileTree Android 触屏入口", () => {
  test("Android 每行有可见 ⋯ 按钮，打开菜单后可选择目录完成移动", async () => {
    setPlatform("android");
    const wrapper = mountTree({ notes: [note("单词.md")], folderNames: ["英语"], activeNotePath: null, dueCount: 0 });
    await wrapper.get('[aria-label="笔记操作：单词"]').trigger("click");
    expect(document.body.textContent).toContain("移动到…");
    bodyButton("移动到…").click();
    await nextTick();
    expect(document.body.textContent).toContain("选择目标文件夹");
    moveDialogButton("英语").click();
    await nextTick();
    expect(wrapper.emitted("move-entries")).toEqual([[[{ kind: "note", from: "单词.md", to: "英语/单词.md" }]]]);
  });

  test("文件夹行同样有 ⋯ 按钮，且不能移动到自身", async () => {
    setPlatform("android");
    const wrapper = mountTree({ notes: [note("英语/单词.md")], folderNames: ["英语"], activeNotePath: null, dueCount: 0 });
    await wrapper.get('[aria-label="文件夹操作：英语"]').trigger("click");
    bodyButton("移动到…").click();
    await nextTick();
    expect(moveDialogButton("英语").disabled).toBe(true);
  });

  test("Android 上 pointerType=touch 不启动拖拽，避免滚动文件树误移动", async () => {
    setPlatform("android");
    const wrapper = mountTree({ notes: [note("单词.md")], folderNames: ["英语"], activeNotePath: null, dueCount: 0 });
    const row = wrapper.get(".tree-row");
    const folder = wrapper.findAll(".tree-row")[0];
    await touchPointer(row.element, "pointerdown", { clientX: 10, clientY: 10 });
    await touchPointer(folder.element, "pointermove", { clientX: 40, clientY: 40 });
    await touchPointer(window, "pointerup");
    expect(wrapper.find(".tree-row.is-dragging").exists()).toBe(false);
    expect(wrapper.emitted("move-entries")).toBeUndefined();
  });

  test("Android 新建输入失焦不取消，可用保存按钮提交", async () => {
    setPlatform("android");
    const wrapper = mountTree({ notes: [], folderNames: [], activeNotePath: null, dueCount: 0 });
    await wrapper.get('header button[title="新建笔记"]').trigger("click");
    const input = wrapper.get("input.tree-input");
    await input.setValue("新笔记");
    await input.trigger("blur");
    expect(wrapper.find("input.tree-input").exists()).toBe(true);
    await wrapper.findAll("button").find((button) => button.text().trim() === "保存")!.trigger("click");
    await nextTick();
    expect(wrapper.emitted("note-created")).toEqual([["", "新笔记"]]);
  });
});
