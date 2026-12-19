import * as backend from "../api/backend";
import type { VaultImportPreview } from "../domain/types";
import { afterVaultActivated } from "../services/appState";
import { leaveAgentVault } from "../services/stores/agentStore";
import * as noteStore from "../services/stores/noteStore";
import * as vaultStore from "../services/stores/vaultStore";
import { resolveError } from "../utils/errorMessage";
import type { ConfirmRequest } from "./useConfirm";

/**
 * Android Vault 归档用例：ZIP 导入走“选择 → 预览 → 确认 → 提交”两段流程，
 * 导出先生成完整 zip 再写入系统保存对话框选中的 content URI。
 * 组件只消费 busy 状态并注入确认框/toast 回调，不直接 invoke。
 */
export interface VaultArchiveOptions {
  showToast(message: string): void;
  /** 失败提示：启动页与主界面展示位置不同，由壳层决定内联还是 toast。 */
  showError(message: string): void;
  confirm(request: ConfirmRequest): Promise<boolean>;
}

/** 构造导入确认框正文：明确替换范围，并在无 .quailcard 时给出额外警告。 */
export function buildVaultImportConfirm(preview: VaultImportPreview, hasCurrentVault: boolean): ConfirmRequest {
  const kb = preview.totalBytes / 1024;
  const size = kb >= 1024 ? kb / 1024 : kb;
  const sizeText = kb >= 1024 ? size.toFixed(1) + " MB" : Math.max(1, Math.round(size)) + " KB";
  const action = hasCurrentVault
    ? "将永久替换应用内 Vault 的全部内容（含笔记、附件、卡片与复习历史）"
    : "将把压缩包导入为应用专属 Vault";
  const missing = preview.hasQuailcard
    ? ""
    : " 注意：压缩包内没有 .quailcard，导入后不会包含卡片与复习历史。";
  return {
    title: "导入 Vault ZIP",
    body: action + "（" + preview.fileCount + " 个文件，约 " + sizeText + "）。此操作不可恢复。" + missing,
    confirmLabel: hasCurrentVault ? "替换并导入" : "导入",
    danger: true,
  };
}

/** 组合 Android Vault ZIP 导入/导出动作，并管理系统级忙碌状态。 */
export function useVaultArchive(options: VaultArchiveOptions) {
  const busy = vaultStore.vaultArchiveBusy;

  /** 导入：选择压缩包 → 校验预览 → 用户确认 → 提交切换 → 刷新各域。 */
  async function importVaultArchive(): Promise<void> {
    if (busy.value || noteStore.noteOperationBusy.value) return;
    await leaveAgentVault();
    if (noteStore.noteOperationBusy.value) return;
    busy.value = true;
    noteStore.noteOperationBusy.value = true;
    let token: string | null = null;
    try {
      await noteStore.notePersistence.flushAll();
      const preview = await backend.prepareAndroidVaultImport();
      if (!preview) return;
      token = preview.token;
      const confirmed = await options.confirm(buildVaultImportConfirm(preview, vaultStore.vaultPath.value !== null));
      if (!confirmed) {
        const pending = token;
        token = null;
        await backend.cancelAndroidVaultImport(pending).catch(() => {});
        return;
      }
      const root = await backend.confirmAndroidVaultImport(token, !preview.hasQuailcard);
      token = null;
      await afterVaultActivated(root, false);
      options.showToast("已导入 Vault");
    } catch (error) {
      options.showError(resolveError(error));
    } finally {
      if (token) await backend.cancelAndroidVaultImport(token).catch(() => {});
      busy.value = false;
      noteStore.noteOperationBusy.value = false;
    }
  }

  /** 导出：先落盘草稿，再由后端生成完整 zip 并写入系统保存目标。 */
  async function exportVaultArchive(): Promise<void> {
    if (busy.value || noteStore.noteOperationBusy.value) return;
    busy.value = true;
    noteStore.noteOperationBusy.value = true;
    try {
      await noteStore.notePersistence.flushAll();
      const result = await backend.exportAndroidVaultZip();
      if (result) {
        options.showToast("已导出 " + (result.fileName || "quailcard-vault.zip"));
      }
    } catch (error) {
      options.showError(resolveError(error));
    } finally {
      busy.value = false;
      noteStore.noteOperationBusy.value = false;
    }
  }

  return { busy, importVaultArchive, exportVaultArchive };
}
