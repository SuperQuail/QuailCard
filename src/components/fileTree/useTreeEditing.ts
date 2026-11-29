import { nextTick, ref } from "vue";
import { documentExtensionOf, MARKDOWN_EXTENSION, stripDocumentExtension } from "../../domain/documentKind";

/** 树内新建的文档类型：笔记、文件夹、单词组与独立卡组走同一套行内输入框。 */
export type CreatingKind = "note" | "folder" | "wordGroup" | "cardDeck";

/** 新建中的条目：parent 为 null 表示根级。 */
export interface CreatingState {
  kind: CreatingKind;
  parent: string | null;
}

/** 重命名中的条目：value 与输入框双向绑定。 */
export interface RenamingState {
  kind: "folder" | "note";
  key: string;
  value: string;
}

/**
 * 文件树行内编辑状态：树内新建（根级或文件夹下）与重命名。
 * 提交动作通过回调交还调用方（emit 由 FileTree 负责），输入框聚焦用回调 ref 收集。
 */
export function useTreeEditing() {
  const creating = ref<CreatingState | null>(null);
  const createValue = ref("");
  const renaming = ref<RenamingState | null>(null);
  const renameBusy = ref(false);
  const renameError = ref("");
  /** 当前渲染的新建输入框（v-for 内的 ref 会被收集成数组，改用回调 ref）。 */
  let createInputElement: HTMLInputElement | null = null;

  /** 回调 ref：记录实际渲染的新建输入框。 */
  function setCreateInput(element: unknown): void {
    if (element instanceof HTMLInputElement) {
      createInputElement = element;
    } else if (element === null) {
      createInputElement = null;
    }
  }

  /** 进入新建模式：展开父文件夹并聚焦输入框。 */
  function startCreating(kind: CreatingKind, parent: string | null, onExpand?: (path: string) => void): void {
    creating.value = { kind, parent };
    createValue.value = "";
    if (parent && onExpand) {
      onExpand(parent);
    }
    void nextTick(() => createInputElement?.focus());
  }

  /** 提交新建：把结果交还回调，由调用方 emit。 */
  function commitCreate(onCreate: (kind: CreatingKind, parent: string | null, value: string) => void): void {
    const state = creating.value;
    const value = createValue.value.trim();
    if (!state || !value) {
      return;
    }
    onCreate(state.kind, state.parent, value);
    creating.value = null;
  }

  /** 取消新建。 */
  function cancelCreate(): void {
    creating.value = null;
  }

  /** 进入重命名模式：预填当前名称。 */
  function startRenaming(kind: "folder" | "note", key: string, currentName: string): void {
    if (renameBusy.value) return;
    renameError.value = "";
    renaming.value = { kind, key, value: currentName };
  }

  /**
   * 由旧路径和新名称计算完整新路径。
   *
   * 契约：文件夹保持纯名称；笔记按旧路径的扩展名补全（x.qword 保持 .qword，x.md 保持 .md）。
   * 用户可能连扩展名一起改，先去掉已知扩展名再补回旧类型，避免出现 a.md.qword。
   */
  function renamePath(oldPath: string, newName: string, isFolder: boolean): string {
    const index = oldPath.lastIndexOf("/");
    const parent = index >= 0 ? oldPath.slice(0, index) : "";
    const typed = newName.trim();
    let name = typed;
    if (!isFolder) {
      const extension = documentExtensionOf(oldPath) || MARKDOWN_EXTENSION;
      name = `${stripDocumentExtension(typed)}${extension}`;
    }
    return parent ? `${parent}/${name}` : name;
  }

  /** 提交重命名：把新路径交还回调，由调用方 emit。 */
  async function commitRename(onRename: (kind: "folder" | "note", oldPath: string, newPath: string) => Promise<void>): Promise<void> {
    const state = renaming.value;
    if (!state || renameBusy.value) {
      return;
    }
    const value = state.value.trim();
    if (!value) { renameError.value = "名称不能为空"; return; }
    const nextPath = renamePath(state.key, value, state.kind === "folder");
    if (nextPath === state.key) { renaming.value = null; return; }
    renameBusy.value = true;
    renameError.value = "";
    try {
      await onRename(state.kind, state.key, nextPath);
      renaming.value = null;
    } catch (error) {
      renameError.value = error instanceof Error ? error.message : "重命名失败，请重试";
    } finally { renameBusy.value = false; }
  }

  /** 取消重命名。 */
  function cancelRename(): void {
    if (renameBusy.value) return;
    renaming.value = null;
    renameError.value = "";
  }

  return {
    creating,
    createValue,
    renaming,
    renameBusy,
    renameError,
    setCreateInput,
    startCreating,
    commitCreate,
    cancelCreate,
    startRenaming,
    commitRename,
    cancelRename,
  };
}
