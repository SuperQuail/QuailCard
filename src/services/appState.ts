import * as backend from "../api/backend";
import type { McpVaultChangedEvent } from "../domain/types";
import * as uiStore from "./stores/uiStore";
import * as vaultStore from "./stores/vaultStore";
import * as noteStore from "./stores/noteStore";
import * as cardStore from "./stores/cardStore";
import * as reviewStore from "./stores/reviewStore";
import * as providerStore from "./stores/providerStore";
import * as typingStore from "./stores/typingStore";
import * as mcpStore from "./stores/mcpStore";
import { leaveAgentVault } from "./stores/agentStore";
import { effectivePermanentDelete, isAndroid, setPlatform } from "./platform";

/**
 * 应用编排层：组合六个域 store，并承载跨域用例（初始化、打开 Vault、打开笔记等）。
 * 组件优先直接消费域 store；useAppState() 仅作为过渡期兼容门面保留。
 */

/** 启动时加载应用数据并分发到各域 store。 */
export async function initialize(): Promise<void> {
  if (uiStore.initialized.value || uiStore.loading.value) {
    return;
  }
  uiStore.loading.value = true;
  uiStore.errorMessage.value = "";
  try {
    const [data, status] = await Promise.all([backend.getBootstrapData(), backend.getVaultStatus()]);
    setPlatform(data.platform);
    vaultStore.vaultPath.value = data.vaultPath;
    vaultStore.recentVaults.value = data.recentVaults;
    noteStore.notes.value = data.notes;
    providerStore.providers.value = data.providers;
    providerStore.activeProviderId.value = data.activeProviderId;
    reviewStore.studyStats.value = data.studyStats;
    reviewStore.aiGradingEnabled.value = data.aiGradingEnabled;
    reviewStore.vocabReviewMode.value = data.vocabReviewMode ?? "dictation";
    if (data.reviewLimits) reviewStore.reviewLimits.value = { ...data.reviewLimits };
    if (data.voiceSettings) reviewStore.voiceSettings.value = { ...data.voiceSettings };
    mcpStore.applyMcpSettings(data.mcpSettings);
    uiStore.fontSize.value = data.fontSize;
    if (data.editorLineWidth) uiStore.editorLineWidth.value = data.editorLineWidth;
    if (data.editorFontFamily) uiStore.editorFontFamily.value = data.editorFontFamily;
    uiStore.permanentDelete.value = effectivePermanentDelete(data.permanentDelete);
    uiStore.updateLinksOnRename.value = data.updateLinksOnRename;
    typingStore.applyPracticeSettings(data.practiceSettings);
    vaultStore.vaultStatus.value = status;
    await vaultStore.loadVaultConfig();
    await vaultStore.loadDataLocations();
    await mcpStore.refreshMcpStatus().catch(() => {});
    if (isAndroid.value) {
      await vaultStore.refreshAndroidVaultState();
    }
    uiStore.applyFontSize();
    uiStore.initialized.value = true;
  } catch (error) {
    uiStore.errorMessage.value = backend.resolveErrorMessage(error);
  } finally {
    uiStore.loading.value = false;
  }
}

/** 选择 Vault：打开后加载笔记与统计，返回是否成功。 */
export async function openVault(path: string): Promise<boolean> {
  await leaveAgentVault();
  if (noteStore.noteOperationBusy.value) return false;
  noteStore.noteOperationBusy.value = true;
  uiStore.errorMessage.value = "";
  try {
    await noteStore.notePersistence.flushAll();
    await vaultStore.openVault(path);
    noteStore.resetForVaultLeave();
    cardStore.clearActiveCards();
    await noteStore.refreshNotes();
    await vaultStore.loadDataLocations();
    await mcpStore.refreshMcpStatus().catch(() => {});
    return true;
  } catch (error) {
    uiStore.errorMessage.value = backend.resolveErrorMessage(error);
    return false;
  } finally { noteStore.noteOperationBusy.value = false; }
}

/** 离开当前 Vault 回到选择页：通知后端停止 MCP 并清空各域残留状态。 */
export async function leaveVault(): Promise<void> {
  await leaveAgentVault();
  if (noteStore.noteOperationBusy.value) return;
  noteStore.noteOperationBusy.value = true;
  try {
    await noteStore.notePersistence.flushAll();
    await backend.closeVault();
    vaultStore.clearVault();
    noteStore.resetForVaultLeave();
    cardStore.clearActiveCards();
    await vaultStore.loadDataLocations();
    await mcpStore.refreshMcpStatus().catch(() => {});
  } catch (error) { uiStore.errorMessage.value = backend.resolveErrorMessage(error); }
  finally { noteStore.noteOperationBusy.value = false; }
}

/**
 * 后端已经激活 Vault 后的统一收尾：发布路径并重载笔记、卡片统计、附件配置与 MCP 状态。
 *
 * Android 的默认库/导入库走这里（后端已 close+open），不再重复调用 open_vault。
 */
export async function afterVaultActivated(root: string, rememberRecent = true): Promise<void> {
  vaultStore.applyOpenedVault(root, rememberRecent);
  noteStore.resetForVaultLeave();
  cardStore.clearActiveCards();
  await noteStore.refreshNotes();
  await vaultStore.loadVaultConfig();
  await vaultStore.loadDataLocations();
  await mcpStore.refreshMcpStatus().catch(() => {});
  if (isAndroid.value) vaultStore.androidVaultExists.value = true;
}

/** Android 打开已存在的应用专属 Vault，并完成与桌面 openVault 相同的刷新。 */
export async function openAndroidVault(): Promise<boolean> {
  await leaveAgentVault();
  if (noteStore.noteOperationBusy.value) return false;
  noteStore.noteOperationBusy.value = true;
  uiStore.errorMessage.value = "";
  try {
    await noteStore.notePersistence.flushAll();
    const root = await backend.openAndroidVault();
    await afterVaultActivated(root, false);
    return true;
  } catch (error) {
    uiStore.errorMessage.value = backend.resolveErrorMessage(error);
    return false;
  } finally {
    noteStore.noteOperationBusy.value = false;
  }
}

/** Android 在应用专属目录新建空白 Vault 并打开。 */
export async function createAndroidVault(): Promise<boolean> {
  await leaveAgentVault();
  if (noteStore.noteOperationBusy.value) return false;
  noteStore.noteOperationBusy.value = true;
  uiStore.errorMessage.value = "";
  try {
    await noteStore.notePersistence.flushAll();
    const root = await backend.createAndroidVault();
    await afterVaultActivated(root, false);
    return true;
  } catch (error) {
    uiStore.errorMessage.value = backend.resolveErrorMessage(error);
    return false;
  } finally {
    noteStore.noteOperationBusy.value = false;
  }
}

/**
 * 响应后端广播的 MCP 外部变更事件：刷新文件树与卡片列表；
 * 若命中当前打开的文档，已保存则静默热重载，存在未保存草稿则保护草稿并提醒用户。
 */
export async function handleMcpVaultChanged(
  event: McpVaultChangedEvent,
  onConflictNotice?: (message: string) => void,
): Promise<void> {
  if (!vaultStore.vaultPath.value || event.kind === "memory") {
    return;
  }
  await noteStore.refreshNotes().catch(() => {});
  const activePath = noteStore.activeNotePath.value;
  if (event.kind === "card") {
    if (!event.path || activePath === event.path) {
      await cardStore.reloadActiveCards().catch(() => {});
    }
    return;
  }
  if (event.kind === "note" && event.path && activePath === event.path) {
    const saveState = noteStore.notePersistence.states.get(event.path);
    if (saveState && saveState.status !== "saved") {
      onConflictNotice?.(`MCP 已更新「${event.path}」，为保护未保存草稿暂未自动覆盖`);
    } else {
      await noteStore.reloadActiveContent().catch(() => {});
    }
    await cardStore.reloadActiveCards().catch(() => {});
  }
}

/** 窗口聚焦时重扫 Vault：刷新笔记列表并重载当前笔记内容。 */
export async function rescanVault(): Promise<void> {
  if (!vaultStore.vaultPath.value || noteStore.noteOperationBusy.value) {
    return;
  }
  noteStore.noteOperationBusy.value = true;
  try {
    await noteStore.notePersistence.flushAll();
    await vaultStore.rescanVault();
    await noteStore.refreshNotes();
  } catch (error) {
    uiStore.errorMessage.value = backend.resolveErrorMessage(error);
  } finally {
    noteStore.noteOperationBusy.value = false;
  }
  await noteStore.reloadActiveContent().catch((error) => { uiStore.errorMessage.value = backend.resolveErrorMessage(error); });
}

/** 打开笔记：加载正文（含索引重建）后加载其卡片。 */
export async function selectNote(path: string): Promise<void> {
  await noteStore.selectNote(path);
  if (noteStore.activeNotePath.value === path) await cardStore.loadActiveCards(path);
}

/** 标签关闭后的空工作区同步清除卡片；调用者须先完成当前草稿保存。 */
export function clearSelectedNote(): void {
  noteStore.clearActiveNote();
  cardStore.clearActiveCards();
}

/** 新建笔记文件并打开（正文与卡片一起就绪）。 */
export async function createNoteFile(folder: string, title: string, body: string): Promise<void> {
  await noteStore.createNoteFile(folder, title, body);
  if (noteStore.activeNotePath.value) {
    await cardStore.loadActiveCards(noteStore.activeNotePath.value);
  }
}

/** 新建单词组并打开：与新建笔记一样，打开后立即让卡片区就绪。 */
export async function createWordGroup(folder: string, title: string): Promise<void> {
  await noteStore.createWordGroup(folder, title);
  if (noteStore.activeNotePath.value) {
    await cardStore.loadActiveCards(noteStore.activeNotePath.value);
  }
}

/** 新建独立卡组（.qdeck）并打开：卡片区同步就绪。 */
export async function createCardDeck(folder: string, title: string): Promise<void> {
  await noteStore.createCardDeck(folder, title);
  if (noteStore.activeNotePath.value) {
    await cardStore.loadActiveCards(noteStore.activeNotePath.value);
  }
}

/** 删除笔记：当前笔记被删时从磁盘完整载入回退笔记，避免空白内容覆盖原文件。 */
export async function deleteNoteFile(path: string, permanent: boolean): Promise<void> {
  const fallbackPath = await noteStore.deleteNoteFile(path, permanent);
  if (fallbackPath) {
    await selectNote(fallbackPath);
  } else if (noteStore.activeNotePath.value) {
    await cardStore.loadActiveCards(noteStore.activeNotePath.value);
  } else {
    cardStore.clearActiveCards();
  }
}

/** 删除文件夹：当前笔记受影响时清空卡片区；`permanent` 与单篇删除同语义。 */
export async function deleteFolder(path: string, permanent: boolean): Promise<void> {
  await noteStore.deleteFolder(path, permanent);
  if (!noteStore.activeNotePath.value) {
    cardStore.clearActiveCards();
  }
}

/** 兼容门面：聚合各域 store 与跨域用例，保持既有组件的扁平调用方式。 */
export function useAppState() {
  return {
    ...uiStore,
    ...vaultStore,
    ...noteStore,
    ...cardStore,
    ...reviewStore,
    ...providerStore,
    initialize,
    openVault,
    leaveVault,
    rescanVault,
    selectNote,
    createNoteFile,
    createWordGroup,
    deleteNoteFile,
    deleteFolder,
  };
}
