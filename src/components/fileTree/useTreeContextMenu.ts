import { ref } from "vue";
import { visualViewportRect } from "../../utils/viewport";

/** 右键菜单目标：kind 决定菜单项，key 是目标路径。 */
export interface ContextTarget {
  kind: "folder" | "note" | "blank";
  key: string;
  x: number;
  y: number;
}

/** 菜单尺寸（视口钳制用）：宽度与各变体的高度；新增菜单项必须同步这里。 */
const MENU_WIDTH = 168;
/** 文件夹菜单：新建笔记 / 单词组 / 卡组 / 导入词表 / 文件夹 / 移动到… / 重命名 / 删除 八项。 */
const FOLDER_MENU_HEIGHT = 272;
/** 空白处菜单：新建笔记 / 单词组 / 卡组 / 导入词表 / 文件夹 五项。 */
const BLANK_MENU_HEIGHT = 176;
/** 笔记菜单：移动到… / 重命名 / 删除 三项。 */
const NOTE_MENU_HEIGHT = 128;

/**
 * 文件树右键菜单状态：打开时按视觉视口尺寸钳制坐标，避免菜单溢出屏幕或被软键盘遮住。
 * 只管理坐标与目标；菜单项动作由 FileTree 接线。
 */
export function useTreeContextMenu() {
  const context = ref<ContextTarget | null>(null);

  /** 计算钳制后的菜单坐标；坐标是 position:fixed 的 layout viewport 坐标，钳制边界取 visualViewport。 */
  function clamp(x: number, y: number, menuHeight: number): { x: number; y: number } {
    const view = visualViewportRect();
    return {
      x: Math.max(view.left + 8, Math.min(x, view.left + view.width - MENU_WIDTH)),
      y: Math.max(view.top + 8, Math.min(y, view.top + view.height - menuHeight)),
    };
  }

  /** 在指定坐标打开文件夹菜单，供右键事件与触屏「⋯」按钮共用。 */
  function openFolderMenuAt(path: string, x: number, y: number): void {
    context.value = { kind: "folder", key: path, ...clamp(x, y, FOLDER_MENU_HEIGHT) };
  }

  /** 在指定坐标打开笔记菜单。 */
  function openNoteMenuAt(path: string, x: number, y: number): void {
    context.value = { kind: "note", key: path, ...clamp(x, y, NOTE_MENU_HEIGHT) };
  }

  /** 打开文件夹右键菜单。 */
  function openFolderMenu(path: string, event: MouseEvent): void {
    event.preventDefault();
    openFolderMenuAt(path, event.clientX, event.clientY);
  }

  /** 打开笔记右键菜单。 */
  function openNoteMenu(path: string, event: MouseEvent): void {
    event.preventDefault();
    openNoteMenuAt(path, event.clientX, event.clientY);
  }

  /** 打开树区空白处的右键菜单。 */
  function openBlankMenu(event: MouseEvent): void {
    event.preventDefault();
    const { x, y } = clamp(event.clientX, event.clientY, BLANK_MENU_HEIGHT);
    context.value = { kind: "blank", key: "", x, y };
  }

  /** 关闭菜单。 */
  function closeMenu(): void {
    context.value = null;
  }

  return { context, openFolderMenu, openNoteMenu, openBlankMenu, openFolderMenuAt, openNoteMenuAt, closeMenu };
}
