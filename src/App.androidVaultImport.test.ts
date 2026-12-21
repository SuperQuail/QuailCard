import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

/**
 * 回归：Android 启动页（view === "vault"）触发 ZIP 导入时，确认框必须可见。
 *
 * 此前 ConfirmDialog 只写在主工作台分支里，启动页发出的确认请求永远不会被渲染，
 * useConfirm 的 Promise 悬挂，vaultArchiveBusy 也就一直是 true（按钮转圈不结束）。
 * 这里只桩化壳层依赖，真实挂载 App 模板与 AndroidVaultSetup / ConfirmDialog。
 */

vi.mock("./api/backend", () => ({
  isTauri: () => false,
  exitApp: vi.fn(),
  importWordList: vi.fn(),
  revealDataFolder: vi.fn(),
  prepareAndroidVaultImport: vi.fn(),
  confirmAndroidVaultImport: vi.fn(),
  cancelAndroidVaultImport: vi.fn(async () => undefined),
  exportAndroidVaultZip: vi.fn(),
}));

vi.mock("./services/appState", () => ({
  initialize: vi.fn(async () => {}),
  openVault: vi.fn(async () => true),
  leaveVault: vi.fn(async () => {}),
  rescanVault: vi.fn(async () => {}),
  selectNote: vi.fn(async () => {}),
  createNoteFile: vi.fn(async () => {}),
  createWordGroup: vi.fn(async () => {}),
  createCardDeck: vi.fn(async () => {}),
  deleteNoteFile: vi.fn(async () => {}),
  deleteFolder: vi.fn(async () => {}),
  clearSelectedNote: vi.fn(),
  handleMcpVaultChanged: vi.fn(async () => {}),
  openAndroidVault: vi.fn(async () => true),
  createAndroidVault: vi.fn(async () => true),
  afterVaultActivated: vi.fn(async () => {}),
}));

vi.mock("./services/stores/uiStore", async () => {
  const { ref } = await import("vue");
  return {
    initialized: ref(true),
    errorMessage: ref(""),
    theme: ref("light"),
    fontSize: ref("standard"),
    editorLineWidth: ref("standard"),
    editorFontFamily: ref("system"),
    permanentDelete: ref(false),
    updateLinksOnRename: ref(true),
    sidePanelTab: ref("cards"),
    applyTheme: vi.fn(),
    applyFontSize: vi.fn(),
    focusTagFilter: vi.fn(),
    toggleTheme: vi.fn(),
    setTheme: vi.fn(async () => {}),
    setFontSize: vi.fn(async () => {}),
    setEditorLineWidth: vi.fn(async () => {}),
    setEditorFontFamily: vi.fn(async () => {}),
    setPermanentDelete: vi.fn(async () => {}),
    setUpdateLinksOnRename: vi.fn(async () => {}),
  };
});

vi.mock("./services/stores/vaultStore", async () => {
  const { ref } = await import("vue");
  return {
    vaultPath: ref<string | null>(null),
    recentVaults: ref<string[]>([]),
    vaultStatus: ref(null),
    vaultConfig: ref({ attachmentFolder: "attachments" }),
    attachmentFolderSaving: ref(false),
    attachmentFolderStatus: ref(""),
    dataLocations: ref({ cardsDir: null, configDir: "" }),
    androidVaultExists: ref(false),
    vaultArchiveBusy: ref(false),
    setAttachmentFolder: vi.fn(async () => {}),
    setVaultPassword: vi.fn(async () => null),
  };
});

vi.mock("./services/stores/noteStore", async () => {
  const { ref } = await import("vue");
  return {
    notes: ref([]),
    extraFolders: ref([]),
    activeNotePath: ref<string | null>(null),
    activeNoteContent: ref(""),
    noteOperationBusy: ref(false),
    lastNotePathChange: ref(null),
    savedAt: ref(0),
    findNote: vi.fn(() => undefined),
    refreshNotes: vi.fn(async () => {}),
    renameNoteFile: vi.fn(async () => {}),
    renameFolder: vi.fn(async () => {}),
    createFolder: vi.fn(async () => {}),
    updateNoteDraft: vi.fn(),
    notePersistence: {
      states: new Map(),
      flushAll: vi.fn(async () => {}),
      flush: vi.fn(async () => {}),
    },
  };
});

vi.mock("./services/stores/cardStore", async () => {
  const { ref } = await import("vue");
  return {
    activeCardId: ref<string | null>(null),
    activeNoteCards: ref([]),
    reloadActiveCards: vi.fn(async () => {}),
  };
});

vi.mock("./services/stores/providerStore", async () => {
  const { ref } = await import("vue");
  return {
    activeProviderId: ref(""),
    providers: ref([]),
    setActiveProvider: vi.fn(async () => {}),
  };
});

vi.mock("./services/stores/videoStore", () => ({ openLogin: vi.fn() }));

vi.mock("./services/stores/agentStore", () => ({
  dismissVideoGuidance: vi.fn(),
  leaveAgentVault: vi.fn(async () => {}),
}));

vi.mock("./services/stores/reviewStore", async () => {
  const { ref } = await import("vue");
  return {
    aiGradingEnabled: ref(false),
    reviewLimits: ref({}),
    studyStats: ref({ dueCount: 0 }),
    voiceSettings: ref({}),
    setAiGradingEnabled: vi.fn(async () => {}),
    setReviewLimits: vi.fn(async () => {}),
    setVoiceSettings: vi.fn(async () => {}),
  };
});

vi.mock("./services/stores/mcpStore", async () => {
  const { ref } = await import("vue");
  return {
    mcpBusy: ref(false),
    mcpSettings: ref({ autoStart: false, port: 27182, requireAuth: true }),
    mcpStatus: ref({ running: false, endpoint: null, boundVault: null, authEnabled: true, error: null }),
    applyMcpStatus: vi.fn(),
    refreshMcpStatus: vi.fn(async () => {}),
    copyMcpClientConfig: vi.fn(async () => {}),
    regenerateMcpToken: vi.fn(async () => {}),
    saveMcpSettings: vi.fn(async () => {}),
    startMcpServer: vi.fn(async () => {}),
    stopMcpServer: vi.fn(async () => {}),
  };
});

vi.mock("./composables/useAgentFlow", async () => {
  const { reactive, ref } = await import("vue");
  return {
    useAgentFlow: vi.fn(() => ({
      state: reactive({ open: false, change: null, videoGuidance: null, draft: "", selectedPaths: [], images: [], readingImages: false }),
      study: ref(null),
      pasteImages: vi.fn(),
      removeImage: vi.fn(),
      openChild: vi.fn(),
      closeChild: vi.fn(),
      refreshChild: vi.fn(),
      refreshChildren: vi.fn(),
      interruptChild: vi.fn(),
      messageChild: vi.fn(),
      resumeGoal: vi.fn(),
      send: vi.fn(),
      regenerate: vi.fn(),
      stop: vi.fn(),
      select: vi.fn(),
      deleteSession: vi.fn(),
      clearQuote: vi.fn(),
      quoteMessage: vi.fn(),
      branchSession: vi.fn(),
      deleteMessage: vi.fn(),
      action: vi.fn(),
      saveMemory: vi.fn(),
      adopt: vi.fn(),
      dismissDrafts: vi.fn(),
      open: vi.fn(),
      resolveCardConfirmation: vi.fn(),
    })),
  };
});

vi.mock("./composables/useAiSplitFlow", async () => {
  const { ref } = await import("vue");
  return {
    useAiSplitFlow: vi.fn(() => ({
      aiSplit: ref({ open: false }),
      providerConfigured: ref(false),
      openAiSplit: vi.fn(),
      closeAiSplit: vi.fn(),
      startAiSplit: vi.fn(),
      stopAiSplit: vi.fn(),
      setAiSplitScope: vi.fn(),
      setAiSplitCount: vi.fn(),
      toggleAiDraft: vi.fn(),
      removeAiDraft: vi.fn(),
      handleAiSplitAdopt: vi.fn(),
    })),
  };
});

vi.mock("./composables/useCardEditorFlow", async () => {
  const { ref } = await import("vue");
  return {
    useCardEditorFlow: vi.fn(() => ({
      cardEditor: ref({ open: false }),
      cardSaving: ref(false),
      reselectCardSource: vi.fn(),
      openCardEditor: vi.fn(),
      openCardEditorFromSelection: vi.fn(),
      handleCardEditorSave: vi.fn(),
      editCard: vi.fn(),
    })),
  };
});

vi.mock("./composables/useNoteActions", () => ({
  useNoteActions: vi.fn(() => ({
    handleSelectNote: vi.fn(),
    handleQuickCapture: vi.fn(async () => true),
    handleDeleteSelection: vi.fn(),
    handleMoveEntries: vi.fn(),
  })),
}));

vi.mock("./composables/useNoteSidebars", async () => {
  const { ref } = await import("vue");
  return {
    useNoteSidebars: vi.fn(() => ({
      backlinks: ref([]),
      jumpToHeading: vi.fn(),
      openBacklink: vi.fn(),
      openLink: vi.fn(),
    })),
  };
});

vi.mock("./composables/useNoteTabs", async () => {
  const { ref } = await import("vue");
  return {
    useNoteTabs: vi.fn(() => ({ tabs: ref([]), close: vi.fn(), closing: ref(false) })),
  };
});

vi.mock("./composables/useReviewSessionFlow", async () => {
  const { ref } = await import("vue");
  return {
    useReviewSessionFlow: vi.fn(() => ({
      reviewSession: ref({ id: null, open: false }),
      startReviewFromNote: vi.fn(),
      startTodayReview: vi.fn(),
      startFilteredReview: vi.fn(),
      openReviewLauncher: vi.fn(),
    })),
  };
});

vi.mock("./composables/useTypingSessionFlow", async () => {
  const { ref } = await import("vue");
  return {
    useTypingSessionFlow: vi.fn(() => ({
      typingSession: ref({ id: null, open: false }),
      startTypingFromNote: vi.fn(),
      startTypingAll: vi.fn(),
      closeTypingSession: vi.fn(),
    })),
  };
});

vi.mock("./composables/useAppLifecycle", () => ({ useAppLifecycle: vi.fn() }));
vi.mock("./composables/useAndroidBackButton", () => ({ useAndroidBackButton: vi.fn() }));
vi.mock("./composables/useVisualViewport", () => ({ useVisualViewport: vi.fn() }));
vi.mock("./composables/useBackLayer", () => ({ dispatchBackLayer: vi.fn(() => false) }));

// 除 Android 启动页与确认框外，壳层子组件只桩化：它们的表单与后端逻辑不在本回归范围。
for (const path of [
  "./components/NoteToolbar.vue",
  "./components/NoteTabs.vue",
  "./components/AiSplitDialog.vue",
  "./components/CardEditor.vue",
  "./components/side/NoteSidePanel.vue",
  "./components/side/NoteSidebar.vue",
  "./components/CommandPalette.vue",
  "./components/EditorPane.vue",
  "./components/wordGroup/WordGroupEditor.vue",
  "./components/cardDeck/CardDeckEditor.vue",
  "./components/QuickCapture.vue",
  "./components/ReviewWorkspace.vue",
  "./components/typing/TypingWorkspace.vue",
  "./components/Ribbon.vue",
  "./components/SettingsOverlay.vue",
  "./components/StatusBar.vue",
  "./components/ToastHost.vue",
  "./components/VaultSetup.vue",
  "./components/agent/AgentWorkspace.vue",
  "./components/agent/AgentDiff.vue",
  "./components/agent/AgentVideoGuidance.vue",
]) {
  vi.doMock(path, () => ({ default: { template: "<div />" } }));
}

import * as backend from "./api/backend";
import { platform } from "./services/platform";
import * as noteStore from "./services/stores/noteStore";
import * as vaultStore from "./services/stores/vaultStore";

/** 构造一份可确认的导入预览。 */
function preview() {
  return {
    token: "token-1",
    sourceName: "backup.zip",
    entryCount: 2,
    fileCount: 1,
    totalBytes: 2048,
    hasQuailcard: true,
    legacyLayout: false,
  };
}

let App: typeof import("./App.vue")["default"];
beforeEach(async () => {
  vi.clearAllMocks();
  platform.value = "android";
  vaultStore.vaultPath.value = null;
  vaultStore.vaultArchiveBusy.value = false;
  vaultStore.androidVaultExists.value = false;
  noteStore.noteOperationBusy.value = false;
  vi.mocked(backend.prepareAndroidVaultImport).mockResolvedValue(preview());
  vi.mocked(backend.confirmAndroidVaultImport).mockResolvedValue("/android/vault");
  if (!App) App = (await import("./App.vue")).default;
});

afterEach(() => {
  platform.value = "desktop";
});

describe("Android 启动页导入 Vault ZIP 的确认框", () => {
  test("确认框在 vault 视图可见，确认后提交导入并释放 busy", async () => {
    const wrapper = mount(App);
    expect(wrapper.text()).toContain("从 ZIP 导入 Vault");
    await wrapper.findAll("button").find((button) => button.text().includes("从 ZIP 导入"))!.trigger("click");
    await flushPromises();

    // 此时 busy=true 且停在等确认的 Promise 上；确认框必须真的渲染出来。
    expect(vaultStore.vaultArchiveBusy.value).toBe(true);
    const dialog = wrapper.find('[role="dialog"]');
    expect(dialog.exists()).toBe(true);
    expect(dialog.text()).toContain("导入 Vault ZIP");

    const confirmButton = dialog.findAll("button").find((button) => button.text() === "导入");
    expect(confirmButton).toBeTruthy();
    await confirmButton!.trigger("click");
    await flushPromises();

    expect(backend.confirmAndroidVaultImport).toHaveBeenCalledWith("token-1", false);
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
    expect(noteStore.noteOperationBusy.value).toBe(false);
    expect(wrapper.find('[role="dialog"]').exists()).toBe(false);
    wrapper.unmount();
  });

  test("确认框取消后返回启动页并释放 busy，不提交导入", async () => {
    const wrapper = mount(App);
    await wrapper.findAll("button").find((button) => button.text().includes("从 ZIP 导入"))!.trigger("click");
    await flushPromises();
    const dialog = wrapper.find('[role="dialog"]');
    expect(dialog.exists()).toBe(true);
    await dialog.findAll("button").find((button) => button.text() === "取消")!.trigger("click");
    await flushPromises();

    expect(backend.confirmAndroidVaultImport).not.toHaveBeenCalled();
    expect(backend.cancelAndroidVaultImport).toHaveBeenCalledWith("token-1");
    expect(vaultStore.vaultArchiveBusy.value).toBe(false);
    expect(noteStore.noteOperationBusy.value).toBe(false);
    expect(wrapper.text()).toContain("从 ZIP 导入 Vault");
    wrapper.unmount();
  });
});
