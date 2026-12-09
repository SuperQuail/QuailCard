import { ref } from "vue";
import * as backend from "../../api/backend";
import type { EditorFontFamilyId, EditorLineWidthId, FontSizeId, ThemeId } from "../../domain/types";

/**
 * UI 域 store：主题、字号、正文排版与全局加载/错误反馈。
 * 只承载界面偏好与全局反馈状态，不涉及任何业务数据。
 */
export const theme = ref<ThemeId>(localStorage.getItem("quailcard.theme") === "dark" ? "dark" : "light");
export const fontSize = ref<FontSizeId>("comfortable");
/** 编辑器行宽档位：comfortable（护眼窄栏 780px）或 wide（宽屏 1280px）。 */
export const editorLineWidth = ref<EditorLineWidthId>("comfortable");
/** 编辑器正文字体档位：serif（衬线）或 sans（无衬线）。 */
export const editorFontFamily = ref<EditorFontFamilyId>("serif");
/** 外部联动请求筛选的标签（点击正文 #tag 或 frontmatter tag chip 时写入）。 */
export const requestedTagFilter = ref<string | null>(null);
/** 删除笔记时是否跳过系统回收站直接永久删除（全局设置，随启动数据下发）。 */
export const permanentDelete = ref(false);
/** 改名/移动笔记时是否自动改写其他笔记里的双链（全局设置，随启动数据下发）。 */
export const updateLinksOnRename = ref(true);
/** 右栏页签：卡片 / 大纲 / 反链。纯界面状态，不落盘。 */
export type SidePanelTab = "cards" | "outline" | "backlinks";
export const sidePanelTab = ref<SidePanelTab>("cards");
/** 左栏页签：文件 / 标签。纯界面状态，不落盘。 */
export type LeftSidebarTab = "files" | "tags";
export const leftSidebarTab = ref<LeftSidebarTab>("files");
export const loading = ref(false);
export const initialized = ref(false);
export const errorMessage = ref("");

/** 设置指定主题并持久化到本地存储。 */
export function setTheme(next: ThemeId): void {
  theme.value = next;
  localStorage.setItem("quailcard.theme", next);
  applyTheme();
}

/** 切换主题并持久化到本地存储。 */
export function toggleTheme(): void {
  setTheme(theme.value === "light" ? "dark" : "light");
}

/** 应用主题类名到根节点。 */
export function applyTheme(): void {
  document.documentElement.classList.toggle("dark", theme.value === "dark");
}

/** 设置字号档位：以后端持久化结果为准。 */
export async function setFontSize(next: FontSizeId): Promise<void> {
  fontSize.value = (await backend.setFontSize(next)) as FontSizeId;
  applyFontSize();
}

/** 设置永久删除开关：以后端持久化结果为准，失败时保持原值。 */
export async function setPermanentDelete(enabled: boolean): Promise<void> {
  permanentDelete.value = await backend.setPermanentDelete(enabled);
}

/** 设置改名联动开关：以后端持久化结果为准，失败时保持原值。 */
export async function setUpdateLinksOnRename(enabled: boolean): Promise<void> {
  updateLinksOnRename.value = await backend.setUpdateLinksOnRename(enabled);
}

/** 应用字号、行宽与正文字体 CSS 变量到正文容器。 */
export function applyFontSize(): void {
  const sizes: Record<FontSizeId, string> = {
    compact: "14px",
    standard: "16px",
    comfortable: "18px",
    large: "20px",
  };
  document.documentElement.style.setProperty("--editor-font-size", sizes[fontSize.value]);
  applyEditorTypography();
}

/** 设置编辑器行宽档位并立即应用到排版变量。 */
export async function setEditorLineWidth(next: EditorLineWidthId): Promise<void> {
  editorLineWidth.value = await backend.setEditorLineWidth(next);
  applyEditorTypography();
}

/** 设置编辑器正文字体档位并立即应用到排版变量。 */
export async function setEditorFontFamily(next: EditorFontFamilyId): Promise<void> {
  editorFontFamily.value = await backend.setEditorFontFamily(next);
  applyEditorTypography();
}

/** 应用行宽与正文字体 CSS 变量：由 AppearanceSettings 与初始化共用。 */
export function applyEditorTypography(): void {
  document.documentElement.style.setProperty(
    "--editor-max-width",
    editorLineWidth.value === "wide" ? "1280px" : "780px",
  );
  document.documentElement.style.setProperty(
    "--editor-font-family",
    editorFontFamily.value === "sans" ? "var(--font-ui)" : "var(--font-serif)",
  );
}

/** 从正文点击标签时联动打开左侧标签面板并定位该标签。 */
export function focusTagFilter(tag: string): void {
  const cleaned = tag.trim().replace(/^#+/, "");
  if (!cleaned) return;
  leftSidebarTab.value = "tags";
  requestedTagFilter.value = cleaned;
}
