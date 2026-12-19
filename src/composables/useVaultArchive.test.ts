import { beforeEach, describe, expect, test, vi } from "vitest";
import type { VaultImportPreview } from "../domain/types";

vi.mock("../api/backend", () => ({
  prepareAndroidVaultImport: vi.fn(),
  confirmAndroidVaultImport: vi.fn(),
  cancelAndroidVaultImport: vi.fn().mockResolvedValue(undefined),
  exportAndroidVaultZip: vi.fn(),
}));
vi.mock("../services/appState", () => ({ afterVaultActivated: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../services/stores/agentStore", () => ({ leaveAgentVault: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../services/stores/noteStore", () => ({
  noteOperationBusy: { value: false },
  notePersistence: { flushAll: vi.fn().mockResolvedValue(undefined) },
}));
vi.mock("../services/stores/vaultStore", () => ({
  vaultArchiveBusy: { value: false },
  vaultPath: { value: "existing" },
}));

import * as backend from "../api/backend";
import { afterVaultActivated } from "../services/appState";
import * as noteStore from "../services/stores/noteStore";
import * as vaultStore from "../services/stores/vaultStore";
import { buildVaultImportConfirm, useVaultArchive } from "./useVaultArchive";

/** 一份带 token 的默认导入预览。 */
function preview(overrides: Partial<VaultImportPreview> = {}): VaultImportPreview {
  return { token: "token-1", sourceName: "backup.zip", entryCount: 3, fileCount: 2, totalBytes: 2048, hasQuailcard: true, legacyLayout: false, ...overrides };
}

/** 用固定回调创建 composable。 */
function setup(confirmed: boolean) {
  const showToast = vi.fn();
  const showError = vi.fn();
  const confirm = vi.fn().mockResolvedValue(confirmed);
  const archive = useVaultArchive({ showToast, showError, confirm });
  return { archive, showToast, showError, confirm };
}

beforeEach(() => {
  vi.clearAllMocks();
  vaultStore.vaultArchiveBusy.value = false;
  noteStore.noteOperationBusy.value = false;
  vaultStore.vaultPath.value = "existing";
  vi.mocked(backend.cancelAndroidVaultImport).mockResolvedValue(undefined);
  vi.mocked(afterVaultActivated).mockResolvedValue(undefined);
});

describe("useVaultArchive", () => {
  test("确认后带 token 提交导入并刷新各域", async () => {
    vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(preview());
    vi.mocked(backend.confirmAndroidVaultImport).mockResolvedValue("/android/vault");
    const { archive, confirm, showToast } = setup(true);
    await archive.importVaultArchive();
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(backend.confirmAndroidVaultImport).toHaveBeenCalledWith("token-1", false);
    expect(afterVaultActivated).toHaveBeenCalledWith("/android/vault", false);
    expect(showToast).toHaveBeenCalledWith("已导入 Vault");
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
    expect(noteStore.noteOperationBusy.value).toBe(false);
  });

  test("用户取消确认时调用 cancel 且不提交", async () => {
    vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(preview());
    const { archive } = setup(false);
    await archive.importVaultArchive();
    expect(backend.cancelAndroidVaultImport).toHaveBeenCalledWith("token-1");
    expect(backend.confirmAndroidVaultImport).not.toHaveBeenCalled();
    expect(afterVaultActivated).not.toHaveBeenCalled();
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
  });

  test("没有 .quailcard 时必须用户确认，确认后 allowMissingQuailcard=true", async () => {
    vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(preview({ hasQuailcard: false }));
    vi.mocked(backend.confirmAndroidVaultImport).mockResolvedValue("/android/vault");
    const { archive, confirm } = setup(true);
    await archive.importVaultArchive();
    const request = confirm.mock.calls[0][0] as { body: string; danger: boolean };
    expect(request.body).toContain(".quailcard");
    expect(request.danger).toBe(true);
    expect(backend.confirmAndroidVaultImport).toHaveBeenCalledWith("token-1", true);
  });

  test("提交失败时 toast 安全消息并清理 token 与 busy", async () => {
    vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(preview());
    vi.mocked(backend.confirmAndroidVaultImport).mockRejectedValue({ code: "VAULT_ARCHIVE_INVALID", message: "压缩包已损坏" });
    const { archive, showError } = setup(true);
    await archive.importVaultArchive();
    expect(showError).toHaveBeenCalledWith("压缩包已损坏");
    expect(backend.cancelAndroidVaultImport).toHaveBeenCalledWith("token-1");
    expect(afterVaultActivated).not.toHaveBeenCalled();
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
    expect(noteStore.noteOperationBusy.value).toBe(false);
  });

  test("用户取消文件选择时静默返回且释放 busy", async () => {
    vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(null);
    const { archive, confirm, showToast } = setup(true);
    await archive.importVaultArchive();
    expect(confirm).not.toHaveBeenCalled();
    expect(showToast).not.toHaveBeenCalled();
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
  });

  test("导出成功 toast 文件名，失败 toast 安全消息；不重置 Vault", async () => {
    vi.mocked(backend.exportAndroidVaultZip).mockResolvedValue({ fileName: "q.zip", bytes: 10, entries: 2 });
    const { archive, showToast, showError } = setup(true);
    await archive.exportVaultArchive();
    expect(showToast).toHaveBeenCalledWith("已导出 q.zip");
    expect(afterVaultActivated).not.toHaveBeenCalled();
    vi.mocked(backend.exportAndroidVaultZip).mockRejectedValue({ message: "空间不足" });
    await archive.exportVaultArchive();
    expect(showError).toHaveBeenCalledWith("空间不足");
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
  });

  test("确认框文案明确替换范围并区分当前是否已有 Vault", () => {
    const withCurrent = buildVaultImportConfirm(preview(), true);
    expect(withCurrent.body).toContain("永久替换");
    expect(withCurrent.body).toContain("2 个文件");
    expect(withCurrent.body).not.toContain(".quailcard");
    const fresh = buildVaultImportConfirm(preview({ hasQuailcard: false }), false);
    expect(fresh.body).toContain("导入为应用专属 Vault");
    expect(fresh.body).toContain(".quailcard");
    expect(fresh.confirmLabel).toBe("导入");
  });
});
