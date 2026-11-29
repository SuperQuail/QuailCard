import { beforeEach, describe, expect, test, vi } from "vitest";
import { handleMcpVaultChanged, leaveVault, openVault, selectNote } from "../appState";
import * as noteStore from "./noteStore";
import * as vaultStore from "./vaultStore";
import * as mcpStore from "./mcpStore";

describe("MCP 前端同步与离开知识库联动", () => {
  beforeEach(async () => {
    noteStore.resetForVaultLeave();
    vaultStore.clearVault();
    await mcpStore.saveMcpSettings({ autoStart: true, port: 27182, requireAuth: true });
  });

  test("打开 Vault 自动进入运行态，离开 Vault 通知后端停止并清空状态", async () => {
    await openVault("D:/DemoVault");
    expect(vaultStore.vaultPath.value).toBe("D:/DemoVault");
    expect(mcpStore.mcpStatus.value.running).toBe(true);

    await leaveVault();
    expect(vaultStore.vaultPath.value).toBeNull();
    expect(mcpStore.mcpStatus.value.running).toBe(false);
  });

  test("MCP 外部修改当前打开笔记时，有未保存草稿应保护不覆盖并提醒用户", async () => {
    await openVault("D:/DemoVault");
    const first = noteStore.notes.value[0];
    expect(first).toBeDefined();
    await selectNote(first.path);

    // 未保存草稿状态：不覆盖正文，触发冲突提示。
    noteStore.updateNoteDraft(first.path, "# 本地未保存改动\n");
    const notice = vi.fn();
    await handleMcpVaultChanged({ kind: "note", path: first.path }, notice);
    expect(noteStore.activeNoteContent.value).toBe("# 本地未保存改动\n");
    expect(notice).toHaveBeenCalledTimes(1);
    expect(notice.mock.calls[0][0]).toContain("未保存草稿");

    await leaveVault();
  });
});
