<script setup lang="ts">
import NoteToolbar from "./components/NoteToolbar.vue";
import NoteTabs from "./components/NoteTabs.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import AiSplitDialog from "./components/AiSplitDialog.vue";
import CardEditor from "./components/CardEditor.vue";
import NoteSidePanel from "./components/side/NoteSidePanel.vue";
import NoteSidebar from "./components/side/NoteSidebar.vue";
import CommandPalette from "./components/CommandPalette.vue";
import EditorPane from "./components/EditorPane.vue";
import WordGroupEditor from "./components/wordGroup/WordGroupEditor.vue";
import CardDeckEditor from "./components/cardDeck/CardDeckEditor.vue";
import QuickCapture from "./components/QuickCapture.vue";
import ReviewWorkspace from "./components/ReviewWorkspace.vue";
import MobileToday from "./components/mobile/MobileToday.vue";
import TypingWorkspace from "./components/typing/TypingWorkspace.vue";
import Ribbon from "./components/Ribbon.vue";
import SettingsOverlay from "./components/SettingsOverlay.vue";
import StatusBar from "./components/StatusBar.vue";
import ToastHost from "./components/ToastHost.vue";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import VaultSetup from "./components/VaultSetup.vue";
import AndroidVaultSetup from "./components/AndroidVaultSetup.vue";
import AgentWorkspace from "./components/agent/AgentWorkspace.vue";
import AgentDiff from "./components/agent/AgentDiff.vue";
import AgentVideoGuidance from "./components/agent/AgentVideoGuidance.vue";
import { useAgentFlow } from "./composables/useAgentFlow";
import { deriveFolderNames } from "./components/fileTree/treeModel";
import { useAiSplitFlow } from "./composables/useAiSplitFlow";
import { useCardEditorFlow } from "./composables/useCardEditorFlow";
import { useNoteActions } from "./composables/useNoteActions";
import { useConfirm } from "./composables/useConfirm";
import { useNoteSidebars } from "./composables/useNoteSidebars";
import { useNoteTabs } from "./composables/useNoteTabs";
import { useReviewSessionFlow } from "./composables/useReviewSessionFlow";
import { useTypingSessionFlow } from "./composables/useTypingSessionFlow";
import { useToast } from "./composables/useToast";
import { useVaultArchive } from "./composables/useVaultArchive";
import { useAppLifecycle } from "./composables/useAppLifecycle";
import { useAndroidBackButton } from "./composables/useAndroidBackButton";
import { useVisualViewport } from "./composables/useVisualViewport";
import { dispatchBackLayer } from "./composables/useBackLayer";
import { countContentWords } from "./markdown/model";
import { createAndroidVault, createCardDeck, createNoteFile, createWordGroup, clearSelectedNote, handleMcpVaultChanged, initialize, leaveVault, openAndroidVault, openVault, rescanVault, selectNote } from "./services/appState";
import { activeCardId, activeNoteCards, reloadActiveCards } from "./services/stores/cardStore";
import { activeNoteContent, activeNotePath, extraFolders, findNote, notes, refreshNotes, renameNoteFile, renameFolder, createFolder, updateNoteDraft, notePersistence, noteOperationBusy, lastNotePathChange, savedAt } from "./services/stores/noteStore";
import { remapNotePath } from "./domain/notePaths";
import { documentKindOf, isWordGroupPath } from "./domain/documentKind";
import { linkTargetsOf } from "./domain/links";
import { tagsOf } from "./domain/tags";
import type { AppendWordGroupResult, McpClientConfigTarget, McpSettings, McpStatus, McpVaultChangedEvent, ReviewLimits, StudyDashboard, VoiceSettings } from "./domain/types";
import { resolveError } from "./utils/errorMessage";
import { activeProviderId, providers, setActiveProvider } from "./services/stores/providerStore";
import { openLogin } from "./services/stores/videoStore";
import { dismissVideoGuidance } from "./services/stores/agentStore";
import { aiGradingEnabled, getStudyDashboard, reviewLimits, setAiGradingEnabled, setReviewLimits, setVoiceSettings, studyStats, voiceSettings } from "./services/stores/reviewStore";
import { applyFontSize, applyTheme, editorFontFamily, editorLineWidth, errorMessage as uiErrorMessage, focusTagFilter, fontSize, initialized, permanentDelete, setEditorFontFamily, setEditorLineWidth, setFontSize, setPermanentDelete, setTheme, setUpdateLinksOnRename, sidePanelTab, theme, toggleTheme, updateLinksOnRename } from "./services/stores/uiStore";
import { androidVaultExists, attachmentFolderSaving, attachmentFolderStatus, dataLocations, recentVaults, setAttachmentFolder, setVaultPassword, vaultConfig, vaultPath, vaultStatus } from "./services/stores/vaultStore";
import { applyMcpStatus, copyMcpClientConfig, mcpBusy, mcpSettings, mcpStatus, refreshMcpStatus, regenerateMcpToken, saveMcpSettings, startMcpServer, stopMcpServer } from "./services/stores/mcpStore";
import { exitApp, importWordList, isTauri, revealDataFolder } from "./api/backend";
import { isAndroid } from "./services/platform";

const { toastMessage, showToast } = useToast();

/** 布局开关：文件树与卡片面板的展开状态。 */
const treeOpen = ref(true);
const panelOpen = ref(false);
const paletteOpen = ref(false);
const captureOpen = ref(false);
const settingsOpen = ref(false);
/** 设置分区：MCP 与工具入口归入 Agent 页，工具的具体配置再打开独立子页；供 openSettings 统一收敛。 */
type SettingsSection = "mcp" | "tools" | "tools:bilibili";
const settingsSection = ref<SettingsSection | null>(null);
/** 设置覆盖层实例：窄屏类别详情里消费返回键，先退回分类列表。 */
const settingsOverlayRef = ref<InstanceType<typeof SettingsOverlay> | null>(null);
const vaultSetupError = ref("");

/** 全局错误广播：初始化完成后转交 Toast 展示并消费，避免错误静默丢失。 */
watch(uiErrorMessage, (message) => {
  if (!message) return;
  if (view.value === "main") {
    showToast(message);
    uiErrorMessage.value = "";
  } else if (view.value === "vault") {
    vaultSetupError.value = message;
  }
});

/** 当前视图：初始化完成后按 Vault 是否存在切换。 */
const view = computed(() => {
  if (!initialized.value) {
    return "loading" as const;
  }
  return vaultPath.value === null ? ("vault" as const) : ("main" as const);
});
/** 当前笔记摘要。 */
const activeNote = computed(() => findNote(activeNotePath.value));
/** Vault 显示名。 */
const vaultName = computed(() => {
  const path = vaultPath.value ?? "";
  return path.split(/[\\/]/).filter(Boolean).pop() ?? "我的知识库";
});
/** 完整文件夹列表：由笔记路径与已建空文件夹推导。 */
const folderList = computed(() => deriveFolderNames(notes.value, extraFolders.value));
/** 当前文档类型：按路径扩展名判定，决定用哪个编辑器与状态栏口径，不新增 NoteSummary 字段。 */
const activeDocumentKind = computed(() => (activeNotePath.value ? documentKindOf(activeNotePath.value) : "markdown"));
/** 双链候选：单词组不参与 [[双链]]，编辑器补全与侧栏解析都只拿 Markdown。 */
const linkTargets = computed(() => linkTargetsOf(notes.value));
/** 当前 Vault 全部唯一标签，供编辑器输入 `#` 时自动补全。 */
const allVaultTags = computed(() => {
  const unique = new Set<string>();
  for (const note of notes.value) {
    for (const tag of tagsOf(note)) unique.add(tag);
  }
  return Array.from(unique).sort((a, b) => a.localeCompare(b, "zh-CN"));
});
/** 编辑器光标行列与选区字数，供底部状态栏实时展示。 */
const editorMetrics = ref({ line: 0, col: 0, selectionCount: 0 });
watch(() => [activeNotePath.value, activeDocumentKind.value], () => {
  editorMetrics.value = { line: 0, col: 0, selectionCount: 0 };
});
/** 点击正文中的 #标签 或属性栏 chip：展开左侧栏并切换到对应标签筛选。 */
function handleEditorTagClick(tag: string): void {
  treeOpen.value = true;
  focusTagFilter(tag);
}
/** 当前 Vault 内的全部单词组，供笔记划词查词时直接挑选收入目标。 */
const wordGroupTargets = computed(() => (
  notes.value
    .filter((note) => isWordGroupPath(note.path))
    .map((note) => ({ path: note.path, title: note.title }))
));
/** 状态栏计数：Markdown 数字数；单词组与独立卡组数已物化卡片。 */
const wordCount = computed(() => (activeDocumentKind.value === "markdown" ? countContentWords(activeNoteContent.value) : activeNoteCards.value.length));
/** 状态栏单位：单词组显示「词」，独立卡组显示「卡」，Markdown 保持「字」。 */
const wordUnit = computed(() => (activeDocumentKind.value === "wordGroup" ? "词" : activeDocumentKind.value === "cardDeck" ? "卡" : "字"));

const { cardEditor, cardSaving, reselectCardSource, openCardEditor, openCardEditorFromSelection, handleCardEditorSave, editCard } = useCardEditorFlow({ showToast });

/** 改名或移动成功后同步已加载卡片与编辑草稿的所属笔记；同步执行才能跟上连续多次移动。 */
watch(lastNotePathChange, (change) => {
  if (!change) return;
  const remap = (path: string): string => remapNotePath(path, change.oldPath, change.newPath);
  activeNoteCards.value = activeNoteCards.value.map((card) => ({ ...card, notePath: remap(card.notePath) }));
  if (cardEditor.value.notePath) cardEditor.value.notePath = remap(cardEditor.value.notePath);
}, { flush: "sync" });

/**
 * 单词组与独立卡组保存后后端会物化卡片：savedAt 变化且当前是结构化组时重载卡片列表。
 * 只读面板与状态栏计数都依赖这份列表，刷新失败只提示不阻塞编辑。
 */
watch(savedAt, () => {
  if ((activeDocumentKind.value !== "wordGroup" && activeDocumentKind.value !== "cardDeck") || !activeNotePath.value) return;
  void reloadActiveCards().catch((error) => { showToast(resolveError(error)); });
});

/** 回传改名结果，输入框只有在后端确认成功后才关闭。 */
async function handleRename(oldPath: string, newPath: string, done: (error?: string) => void, action: typeof renameNoteFile): Promise<void> {
  try { await action(oldPath, newPath); done(); }
  catch (error) { done(resolveError(error)); }
}

const editorPane = ref<InstanceType<typeof EditorPane> | null>(null);
const { aiSplit, providerConfigured, openAiSplit, closeAiSplit, startAiSplit, stopAiSplit, setAiSplitScope, setAiSplitCount, toggleAiDraft, removeAiDraft, handleAiSplitAdopt } = useAiSplitFlow({ showToast, getSelection: () => editorPane.value?.getSelection() ?? null });
const agent = useAgentFlow({ showToast, selectNote, openSplit: openAiSplit });
const agentState = agent.state;
const { reviewSession, startReviewFromNote, startTodayReview, startFilteredReview, openReviewLauncher } = useReviewSessionFlow({ showToast });

/** 手机端「今日」一页纸的数据：只在 Android 主视图可见且不在复习时拉取。 */
const mobileDashboard = ref<StudyDashboard | null>(null);
const mobileDashboardLoading = ref(false);
const mobileDashboardError = ref("");
let mobileDashboardRequest = 0;

/** 拉取学习看板；用请求序号丢弃过期响应，避免快速切换时旧数据回写。 */
async function refreshMobileDashboard(): Promise<void> {
  if (!isAndroid.value || view.value !== "main") return;
  const request = ++mobileDashboardRequest;
  mobileDashboardLoading.value = true;
  mobileDashboardError.value = "";
  try {
    const data = await getStudyDashboard();
    if (request === mobileDashboardRequest) mobileDashboard.value = data;
  } catch (error) {
    if (request === mobileDashboardRequest) mobileDashboardError.value = resolveError(error);
  } finally {
    if (request === mobileDashboardRequest) mobileDashboardLoading.value = false;
  }
}

// 进入主视图、Android 平台、或复习会话关闭后刷新今日页数据（复习会改变到期数）。
watch(
  () => [view.value, isAndroid.value, reviewSession.value.open] as const,
  ([nextView, android, reviewOpen]) => {
    if (nextView === "main" && android && !reviewOpen) void refreshMobileDashboard();
  },
  { immediate: true },
);
const { typingSession, startTypingFromNote, startTypingAll, closeTypingSession } = useTypingSessionFlow({ showToast });

/**
 * 进入复习或打字前先落盘当前草稿并重载卡片。
 * 单词组卡片只在保存时物化，不同步就会漏掉刚填好的页。
 */
async function flushDocumentCards(): Promise<boolean> {
  if (!activeNotePath.value) return true;
  try {
    await notePersistence.flush(activeNotePath.value);
    await reloadActiveCards();
    return true;
  } catch (error) {
    showToast(resolveError(error));
    return false;
  }
}

/** 进入复习：落盘失败只提示，不带着旧卡片开始。 */
async function startReviewCurrent(): Promise<void> {
  if (await flushDocumentCards()) {
    startReviewFromNote();
  }
}

/** 进入打字背诵：与复习同一套前置，词池才包含刚保存的单词。 */
async function startTypingCurrent(): Promise<void> {
  if (await flushDocumentCards()) {
    startTypingFromNote();
  }
}
/** 收起所有独立工作区，切回笔记编辑主视图。 */
function closeWorkspaces(): void {
  agentState.open = false;
  reviewSession.value.open = false;
  typingSession.value.open = false;
}

/** 丝带按钮点击：若当前工作区已处于激活态则切回笔记，避免单向困在工作区。 */
function toggleAgentWorkspace(): void {
  if (agentState.open) { agentState.open = false; return; }
  void agent.open();
}
function toggleReviewWorkspace(): void {
  if (reviewSession.value.open) { reviewSession.value.open = false; return; }
  startTodayReview();
}
function toggleTypingWorkspace(): void {
  if (typingSession.value.open) { typingSession.value.open = false; return; }
  startTypingAll();
}

/** 工作区互斥展示；隐藏复习时保留已挂载的会话和作答草稿。 */
watch(() => reviewSession.value.open, (open) => { if (open) { agentState.open = false; typingSession.value.open = false; } }, { flush: "sync" });
/** 仅在进入窄屏时收起遮住对话的文件抽屉，仍允许用户随后手动展开。 */
const narrowAgentWindow = window.matchMedia?.("(max-width: 767px)");
function closeAgentTreeOnNarrow(): void {
  if (agentState.open && (narrowAgentWindow?.matches ?? window.innerWidth < 768)) treeOpen.value = false;
}
onMounted(() => narrowAgentWindow?.addEventListener?.("change", closeAgentTreeOnNarrow));
onBeforeUnmount(() => narrowAgentWindow?.removeEventListener?.("change", closeAgentTreeOnNarrow));
watch(() => agentState.open, (open) => {
  if (!open) return;
  reviewSession.value.open = false;
  typingSession.value.open = false;
  closeAgentTreeOnNarrow();
}, { flush: "sync" });
watch(() => typingSession.value.open, (open) => { if (open) { agentState.open = false; reviewSession.value.open = false; } }, { flush: "sync" });
/** 确认框状态：壳层只做 Promise 接线，业务策略仍在各用例层。 */
const { request: confirmRequest, ask: askConfirm, settle: settleConfirm } = useConfirm();
const { handleSelectNote, handleQuickCapture, handleDeleteSelection, handleMoveEntries } = useNoteActions({
  showToast,
  confirm: askConfirm,
  onNoteOpened: () => {
    closeWorkspaces();
    if (window.innerWidth < 768) {
      treeOpen.value = false;
    }
  },
});
/** Android Vault ZIP 导入/导出：确认框与 toast 由壳层注入，业务在 composable。 */
const { busy: vaultArchiveBusy, importVaultArchive, exportVaultArchive } = useVaultArchive({
  showToast,
  showError: (message) => {
    if (view.value === "vault") vaultSetupError.value = message;
    else showToast(message);
  },
  confirm: askConfirm,
});

/** 侧栏与双链跳转：左栏页签、大纲定位、反链与 [[链接]] 打开。 */
const { backlinks, jumpToHeading, openBacklink, openLink } = useNoteSidebars({
  editor: editorPane,
  openNote: handleSelectNote,
  createNote: (title, folder) => handleQuickCapture(title, folder, ""),
  askConfirm,
  linkTargets,
});
/** 编辑器视口顶部的字符偏移：右侧大纲据此高亮当前小节。 */
const viewportOffset = ref(0);

/** 标签只跟踪实际打开的笔记，保存失败时保留页面而不是丢弃草稿。 */
const { tabs: noteTabs, close: closeNoteTab, closing: tabClosing } = useNoteTabs({
  notes, activePath: activeNotePath, vaultPath, pathChange: lastNotePathChange, busy: noteOperationBusy,
  select: handleSelectNote, flush: (path) => notePersistence.flush(path), clearActive: clearSelectedNote, onError: showToast,
});

/** 快速捕获创建笔记，成功后关闭对话框。 */
async function submitQuickCapture(title: string, folder: string, body: string): Promise<void> {
  if (await handleQuickCapture(title, folder, body)) {
    captureOpen.value = false;
  }
}

/** 新建笔记文件：成功后切回编辑区，失败弹提示。 */
async function handleCreateNote(folder: string, title: string): Promise<void> {
  try {
    await createNoteFile(folder, title, "");
    closeWorkspaces();
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 新建单词组：失败只提示原因，成功后切回编辑区。 */
async function handleCreateWordGroup(folder: string, title: string): Promise<void> {
  try {
    await createWordGroup(folder, title);
    closeWorkspaces();
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 新建独立卡组（.qdeck）：失败只提示原因，成功后切回编辑区。 */
async function handleCreateCardDeck(folder: string, title: string): Promise<void> {
  try {
    await createCardDeck(folder, title);
    closeWorkspaces();
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 通用设置异步动作包装：统一捕获异常并以 Toast 反馈。 */
async function runSettingAction(action: () => Promise<unknown>): Promise<void> {
  try {
    await action();
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 打开设置覆盖层并可选定位到特定小节。 */
function openSettings(section: SettingsSection | null = null): void {
  settingsSection.value = section;
  settingsOpen.value = true;
}

/** Agent 视频工具缺少登录或转写配置时的确认动作：跳到设置工具页，登录类引导顺带发起扫码登录。 */
function handleVideoGuidanceConfirm(): void {
  const guidance = agentState.videoGuidance;
  dismissVideoGuidance();
  openSettings("tools:bilibili");
  if (guidance?.kind === "login") void openLogin();
}

/** 更换 Vault：先收起设置层再切库，避免选完新库后设置遮罩残留。 */
async function handleChangeVault(): Promise<void> {
  settingsOpen.value = false;
  settingsSection.value = null;
  vaultSetupError.value = "";
  await leaveVault();
}

/** 从启动页打开 Vault：记录失败信息供界面就地展示。 */
async function handleOpenVaultFromSetup(path: string): Promise<void> {
  vaultSetupError.value = "";
  const ok = await openVault(path);
  if (!ok && uiErrorMessage.value) {
    vaultSetupError.value = uiErrorMessage.value;
    uiErrorMessage.value = "";
  }
}

/** Android 启动页打开应用专属 Vault；失败时把安全错误显示在启动页内。 */
async function handleOpenAndroidVaultFromSetup(): Promise<void> {
  vaultSetupError.value = "";
  const ok = await openAndroidVault();
  if (!ok && uiErrorMessage.value) {
    vaultSetupError.value = uiErrorMessage.value;
    uiErrorMessage.value = "";
  }
}

/** Android 启动页新建空白 Vault 并打开。 */
async function handleCreateAndroidVaultFromSetup(): Promise<void> {
  vaultSetupError.value = "";
  const ok = await createAndroidVault();
  if (!ok && uiErrorMessage.value) {
    vaultSetupError.value = uiErrorMessage.value;
    uiErrorMessage.value = "";
  }
}

/** 设置保险库密码：将成功/失败回传给安全设置表单。 */
async function handleSetVaultPassword(password: string, done: (error?: string) => void): Promise<void> {
  try {
    await setVaultPassword(password);
    showToast("密码保护已启用");
    done();
  } catch (error) {
    done(resolveError(error));
  }
}

/** 聚焦指定卡片：展开右栏并切到卡片页签，确保选中反馈可见。 */
function focusCardInPanel(cardId: string): void {
  activeCardId.value = cardId;
  sidePanelTab.value = "cards";
  panelOpen.value = true;
}

/** 保存每日复习上限偏好并给出确认提示。 */
async function handleSaveReviewLimits(limits: ReviewLimits): Promise<void> {
  try {
    await setReviewLimits(limits);
    showToast("每日复习上限已保存");
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 保存语音模拟面试偏好，失败时仅提示不阻断当前编辑。 */
async function handleSaveVoiceSettings(settings: VoiceSettings): Promise<void> {
  try {
    await setVoiceSettings(settings);
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 保存本机 MCP 设置并在需要时平滑重启。 */
async function handleSaveMcpSettings(settings: McpSettings): Promise<void> {
  try {
    await saveMcpSettings(settings);
    showToast("MCP 设置已保存");
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 手动启动本机 MCP 服务。 */
async function handleStartMcp(): Promise<void> {
  try {
    await startMcpServer();
    showToast("本机 MCP 服务已启动");
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 手动停止本机 MCP 服务。 */
async function handleStopMcp(): Promise<void> {
  try {
    await stopMcpServer();
    showToast("本机 MCP 服务已停止");
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 重置本机 MCP Bearer Token：高破坏性操作，确认后执行。 */
async function handleRegenerateMcpToken(): Promise<void> {
  const confirmed = await askConfirm({
    title: "重置 MCP Bearer Token？",
    body: "旧 Token 会立即失效，已连接的外部 MCP 客户端需要重新粘贴配置。",
    confirmLabel: "确认重置",
    danger: true,
  });
  if (!confirmed) return;
  try {
    await regenerateMcpToken();
    showToast("已重新生成 MCP Bearer Token，请更新外部客户端配置");
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 通过后端直接把 MCP 客户端配置写入系统剪贴板。 */
async function handleCopyMcpConfig(target: McpClientConfigTarget): Promise<void> {
  try {
    await copyMcpClientConfig(target);
    const label = target === "claude_code" ? "Claude Code 命令" : target === "endpoint_only" ? "MCP 端点地址" : "MCP 客户端配置 JSON";
    showToast(`已复制${label}到剪贴板`);
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 从外部 TXT/CSV/TSV 词表离线导入生成 .qword，并自动打开查看。 */
async function handleImportWordList(folder: string): Promise<void> {
  try {
    const result = await importWordList(folder);
    if (!result) return;
    await refreshNotes();
    await handleSelectNote(result.path);
    const enriched = result.enrichedCount > 0 ? `，词典补全 ${result.enrichedCount} 个` : "";
    const skipped = result.skippedDuplicates > 0 ? `，跳过重复 ${result.skippedDuplicates} 个` : "";
    showToast(`已导入 ${result.importedCount} 个单词到「${result.title}」${enriched}${skipped}`);
  } catch (error) {
    showToast(resolveError(error));
  }
}

/** 笔记划词收词完成：刷新文件列表与卡片统计并给出即时提示。 */
async function handleWordCollected(result: AppendWordGroupResult): Promise<void> {
  try {
    await refreshNotes();
  } catch {
    // 刷新列表失败不覆盖已收词的反馈。
  }
  showToast(result.duplicate ? `该单词已在「${result.title}」中` : `已加入单词组「${result.title}」`);
}

/** 在系统文件管理器中打开数据目录，失败时以 toast 提示。 */
async function handleRevealDataFolder(target: "cards" | "config"): Promise<void> {
  try {
    await revealDataFolder(target);
  } catch (error) {
    showToast((error as { message?: string })?.message ?? "无法打开文件夹");
  }
}

/** 运行命令面板动作。 */
function runCommand(actionId: string): void {
  if (actionId === "new-note" || actionId === "capture") {
    captureOpen.value = true;
  } else if (actionId === "today-review") {
    startTodayReview();
  } else if (actionId === "typing-practice") {
    startTypingAll();
  } else if (actionId === "toggle-theme") {
    toggleTheme();
  } else if (actionId === "toggle-panel") {
    panelOpen.value = !panelOpen.value;
  } else if (actionId === "settings") {
    settingsOpen.value = true;
  } else if (actionId === "export-vault-zip") {
    // 复用设置页的 Vault ZIP 导出：先落盘草稿，再交给系统保存对话框选目标。
    void exportVaultArchive();
  }
}

/** 关闭最上层覆盖层；返回是否真的关闭了一层，供 Android 返回键复用 Esc 的关闭顺序。 */
function closeTopOverlay(): boolean {
  if (cardEditor.value.open) {
    if (cardSaving.value) return false;
    cardEditor.value.open = false;
    return true;
  }
  if (aiSplit.value.open) {
    closeAiSplit();
    return true;
  }
  if (paletteOpen.value) {
    paletteOpen.value = false;
    return true;
  }
  if (captureOpen.value) {
    captureOpen.value = false;
    return true;
  }
  if (settingsOpen.value) {
    if (settingsOverlayRef.value?.handleSettingsBack()) return true;
    settingsOpen.value = false;
    settingsSection.value = null;
    return true;
  }
  if (agentState.change) {
    agentState.change = null;
    return true;
  }
  if (agentState.videoGuidance) {
    dismissVideoGuidance();
    return true;
  }
  return false;
}

/** Android 返回键：确认框 → 壳层浮层 → 组件局部浮层 → 窄屏抽屉 → 工作区 → 退出。 */
function handleAndroidBack(): void {
  if (confirmRequest.value) {
    settleConfirm(false);
    return;
  }
  if (closeTopOverlay()) return;
  // 组件内局部浮层（菜单/划词条/工作区自己的确认）先于抽屉消费，避免抽屉关了菜单还浮着。
  if (dispatchBackLayer()) return;
  // 抽屉是 fixed 覆盖层；窄屏下先于工作区关闭，避免返回键直接退出工作区。
  if (window.innerWidth < 768 && treeOpen.value) {
    treeOpen.value = false;
    return;
  }
  if (window.innerWidth < 1024 && panelOpen.value) {
    panelOpen.value = false;
    return;
  }
  if (agentState.open) {
    agentState.open = false;
    return;
  }
  void leaveAndroidApp();
}

/** 根层返回：先落盘全部草稿再结束 Activity；写盘失败也放行退出，内存草稿仍会保留到进程结束。 */
async function leaveAndroidApp(): Promise<void> {
  try { await notePersistence.flushAll(); } catch { /* 退出优先。 */ }
  try { await exitApp(); } catch { showToast("无法退出应用"); }
}

/** 回前台：5 秒节流由生命周期组合函数统一处理；Android 再对账后台期间可能丢失的 MCP 事件与卡片。 */
useAppLifecycle({
  flushDrafts: () => notePersistence.flushAll(),
  onForeground: (android) => {
    void rescanVault();
    if (!android) return;
    void refreshMcpStatus().catch(() => {});
    void reloadActiveCards().catch(() => {});
  },
});
useAndroidBackButton(handleAndroidBack);
useVisualViewport();

/** 全局快捷键仅在已进入主工作台时生效；Alt+B 仅在无遮挡的笔记工作区切换右栏。 */
function handleGlobalKeydown(event: KeyboardEvent): void {
  if (view.value !== "main" || event.isComposing || event.keyCode === 229) return;
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    paletteOpen.value = !paletteOpen.value;
    return;
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "n") {
    event.preventDefault();
    captureOpen.value = true;
    return;
  }
  if (event.key === "Escape") {
    if (confirmRequest.value) return;
    closeTopOverlay();
    return;
  }
  if (event.altKey && !event.ctrlKey && !event.metaKey && event.key.toLowerCase() === "b" && !agentState.open && !reviewSession.value.open && !typingSession.value.open
    && !settingsOpen.value && !paletteOpen.value && !captureOpen.value && !cardEditor.value.open && !aiSplit.value.open && !agentState.change) {
    event.preventDefault();
    panelOpen.value = !panelOpen.value;
  }
}

/** 屏蔽非表单区的浏览器原生右键菜单；普通输入框保留原生复制粘贴菜单。 */
function preventNativeContextMenu(event: MouseEvent): void {
  // Android 的长按选区/粘贴菜单是原生的，必须放行；桌面仍屏蔽非表单区右键。
  if (isAndroid.value) return;
  const target = event.target as HTMLElement | null;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return;
  }
  if (target?.isContentEditable && !target.closest(".cm-editor")) {
    return;
  }
  event.preventDefault();
}

const mcpUnlisteners: Array<() => void> = [];

onMounted(() => {
  applyTheme();
  applyFontSize();
  void initialize();
  window.addEventListener("keydown", handleGlobalKeydown);
  window.addEventListener("contextmenu", preventNativeContextMenu);
  if (isTauri()) {
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      mcpUnlisteners.push(await listen<McpStatus>("mcp://status-changed", (event) => {
        applyMcpStatus(event.payload);
      }));
      mcpUnlisteners.push(await listen<McpVaultChangedEvent>("mcp://vault-changed", (event) => {
        void handleMcpVaultChanged(event.payload, showToast);
      }));
    }).catch(() => {});
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeydown);
  window.removeEventListener("contextmenu", preventNativeContextMenu);
  while (mcpUnlisteners.length > 0) {
    mcpUnlisteners.pop()?.();
  }
});

watch(() => theme.value, applyTheme);
</script>

<template>
  <div v-if="view === 'loading'" class="app-safe-page flex min-h-screen flex-col items-center justify-center gap-3 bg-bg px-6 text-center text-[12px] text-ink-3">
    <template v-if="uiErrorMessage">
      <p class="max-w-md text-danger">{{ uiErrorMessage }}</p>
      <button type="button" class="primary-btn" @click="void initialize()">重试加载</button>
    </template>
    <template v-else>正在加载本地数据…</template>
  </div>

  <AndroidVaultSetup
    v-else-if="view === 'vault' && isAndroid"
    :has-vault="androidVaultExists"
    :opening="noteOperationBusy || vaultArchiveBusy"
    :error="vaultSetupError"
    @open-vault="void handleOpenAndroidVaultFromSetup()"
    @create-vault="void handleCreateAndroidVaultFromSetup()"
    @import-vault="void importVaultArchive()"
  />

  <VaultSetup
    v-else-if="view === 'vault'"
    :recents="recentVaults"
    :opening="noteOperationBusy"
    :error="vaultSetupError"
    @open-vault="(path) => void handleOpenVaultFromSetup(path)"
  />

  <div v-else class="app-shell flex min-h-0 flex-col overflow-hidden">
    <div class="flex min-h-0 flex-1">
      <Ribbon
        :agent-open="agentState.open"
        :review-open="reviewSession.open"
        :typing-open="typingSession.open"
        @open-agent="toggleAgentWorkspace"
        :tree-open="treeOpen"
        :due-count="studyStats.dueCount"
        :dark="theme === 'dark'"
        @toggle-tree="treeOpen = !treeOpen"
        @open-palette="paletteOpen = true"
        @open-capture="captureOpen = true"
        @open-review="toggleReviewWorkspace"
        @open-typing="toggleTypingWorkspace"
        @toggle-theme="toggleTheme"
        @open-settings="openSettings()"
      />

      <aside
        class="qc-drawer-left shrink-0 overflow-hidden border-r border-hairline bg-bg-side transition-[width] duration-200 max-md:fixed max-md:inset-y-0 max-md:left-[52px] max-md:z-40 max-md:shadow-xl"
        :inert="!treeOpen"
        :class="treeOpen ? 'w-[252px]' : 'w-0 border-r-0'"
      >
        <div class="h-full w-[252px]">
          <NoteSidebar
            :notes="notes"
            :folder-names="folderList"
            :active-note-path="activeNotePath"
            :due-count="studyStats.dueCount"
            :path-change="lastNotePathChange"
            @select-note="(path) => void handleSelectNote(path)"
            @note-created="(folder, title) => void handleCreateNote(folder, title)"
            @word-group-created="(folder, title) => void handleCreateWordGroup(folder, title)"
            @card-deck-created="(folder, title) => void handleCreateCardDeck(folder, title)"
            @import-word-list="(folder) => void handleImportWordList(folder)"
            @folder-created="(path) => void runSettingAction(() => createFolder(path))"
            @rename-note="(oldPath, newPath, done) => void handleRename(oldPath, newPath, done, renameNoteFile)"
            @delete-note="(path) => void handleDeleteSelection([{ kind: 'note', path }])"
            @rename-folder="(oldPath, newPath, done) => void handleRename(oldPath, newPath, done, renameFolder)"
            @delete-folder="(path) => void handleDeleteSelection([{ kind: 'folder', path }])"
            @delete-selection="(items) => void handleDeleteSelection(items)"
            @move-entries="(moves) => void handleMoveEntries(moves)"
            @open-review="startTodayReview"
          />
        </div>
      </aside>
      <div v-if="treeOpen" class="qc-drawer-left-backdrop fixed inset-0 left-[52px] z-30 bg-ink/30 md:hidden" @click="treeOpen = false" />

      <AgentWorkspace v-if="agentState.open" :study="agent.study" :word-groups="wordGroupTargets" @collected="handleWordCollected"
        :images="agentState.images" :reading-images="agentState.readingImages" @paste-images="agent.pasteImages" @remove-image="agent.removeImage"
        :session="agentState.session" :sessions="agentState.sessions" :run="agentState.run" :draft="agentState.draft"
        :selected-paths="agentState.selectedPaths" :quoted-message="agentState.quotedMessage" :provider-id="activeProviderId" :providers="providers" :notes="notes"
        :memory="agentState.memory" :error="agentState.error" :loading="agentState.loading" :sending="agentState.sending"
        :children="agentState.children" :children-error="agentState.childrenError" :child-detail="agentState.childDetail"
        @open-child="agent.openChild" @close-child="agent.closeChild" @refresh-child="agent.refreshChild"
        @refresh-children="agent.refreshChildren"
        @interrupt-child="agent.interruptChild" @message-child="agent.messageChild" @resume-goal="agent.resumeGoal"
        :ai-grading="aiGradingEnabled" :review-flow="agent.reviewFlow"
        :suspended="settingsOpen || paletteOpen || captureOpen || reviewSession.open || typingSession.open || aiSplit.open || Boolean(agentState.change)"
        @send="agent.send" @regenerate="agent.regenerate" @stop="agent.stop" @new-session="agent.select()" @session="agent.select" @delete-session="agent.deleteSession"
        @clear-quote="agent.clearQuote" @quote="agent.quoteMessage" @branch="agent.branchSession" @delete-message="agent.deleteMessage"
        @close="agentState.open = false" @settings="openSettings()"
        @draft="agentState.draft = $event" @scope="agentState.selectedPaths = $event"
        :answering-card-operation="agentState.answeringCardOperation" @resolve-card-confirmation="agent.resolveCardConfirmation"
        @action="agent.action" @memory="agent.saveMemory" @adopt="agent.adopt" @dismiss-drafts="agent.dismissDrafts" />
      <ReviewWorkspace
        v-if="reviewSession.id" v-show="reviewSession.open" :key="reviewSession.id"
        :title="reviewSession.title" :note-path="reviewSession.notePath" :include-all="reviewSession.includeAll"
        :launcher="reviewSession.launcher" :filter="reviewSession.filter" :practice-only="reviewSession.practiceOnly"
        :notes="notes" :folder-names="folderList"
        :suspended="!reviewSession.open || settingsOpen || paletteOpen || captureOpen || aiSplit.open || cardEditor.open || Boolean(agentState.change)"
        @close="reviewSession.open = false"
        @start-filtered="startFilteredReview"
        @open-launcher="openReviewLauncher"
      />
      <TypingWorkspace
        v-if="typingSession.id" v-show="typingSession.open" :key="typingSession.id"
        :title="typingSession.title" :note-path="typingSession.notePath" :scope="typingSession.scope"
        :confirm="askConfirm"
        :suspended="!typingSession.open || settingsOpen || paletteOpen || captureOpen || aiSplit.open || cardEditor.open || Boolean(agentState.change) || Boolean(confirmRequest)"
        @close="closeTypingSession"
      />
      <main v-if="!agentState.open && !reviewSession.open && !typingSession.open" class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-bg-paper">
        <WordGroupEditor
          v-if="activeNote && activeDocumentKind === 'wordGroup'"
          :note-path="activeNote.path"
          :tabs="noteTabs" :tabs-busy="tabClosing || noteOperationBusy"
          @select-tab="(path) => void handleSelectNote(path)" @close-tab="(path) => void closeNoteTab(path)"
          :panel-open="panelOpen"
          @toggle-panel="panelOpen = !panelOpen"
          :content="activeNoteContent"
          :read-only="noteOperationBusy"
          :suspended="settingsOpen || paletteOpen || captureOpen || aiSplit.open || cardEditor.open || Boolean(agentState.change) || Boolean(confirmRequest)"
          :confirm="askConfirm"
          @save-content="updateNoteDraft"
          @start-review="() => void startReviewCurrent()"
          @start-typing="() => void startTypingCurrent()"
        />
        <CardDeckEditor
          v-else-if="activeNote && activeDocumentKind === 'cardDeck'"
          :note-path="activeNote.path"
          :tabs="noteTabs" :tabs-busy="tabClosing || noteOperationBusy"
          @select-tab="(path) => void handleSelectNote(path)" @close-tab="(path) => void closeNoteTab(path)"
          :panel-open="panelOpen"
          @toggle-panel="panelOpen = !panelOpen"
          :content="activeNoteContent"
          :read-only="noteOperationBusy"
          :suspended="settingsOpen || paletteOpen || captureOpen || aiSplit.open || cardEditor.open || Boolean(agentState.change) || Boolean(confirmRequest)"
          :confirm="askConfirm"
          @save-content="updateNoteDraft"
          @start-review="() => void startReviewCurrent()"
        />
        <EditorPane
          v-else-if="activeNote"
          ref="editorPane"
          :note-path="activeNote.path"
          :tabs="noteTabs" :tabs-busy="tabClosing || noteOperationBusy"
          @select-tab="(path) => void handleSelectNote(path)" @close-tab="(path) => void closeNoteTab(path)"
          :panel-open="panelOpen"
          @toggle-panel="panelOpen = !panelOpen"
          :content="activeNoteContent"
          :dark="theme === 'dark'"
          :read-only="noteOperationBusy"
          :cards="activeNoteCards"
          @card-click="focusCardInPanel"
          @create-card="openCardEditorFromSelection"
          @save-content="updateNoteDraft"
          :link-targets="linkTargets"
          :tags="allVaultTags"
          :word-groups="wordGroupTargets"
          @word-collected="(result) => void handleWordCollected(result)"
          @viewport-change="viewportOffset = $event"
          @editor-metrics="editorMetrics = $event"
          @open-link="(target) => void openLink(target)"
          @tag-click="handleEditorTagClick"
          @toast="showToast"
        />
        <template v-else>
          <!-- 手机端没有打开的笔记时，以「今日」一页纸作为首页；桌面端保持原空态。 -->
          <MobileToday
            v-if="isAndroid"
            :dashboard="mobileDashboard"
            :notes="notes"
            :loading="mobileDashboardLoading"
            :error="mobileDashboardError"
            @start-review="startTodayReview"
            @open-launcher="openReviewLauncher"
            @open-note="(path) => void handleSelectNote(path)"
          />
          <template v-else>
            <NoteTabs v-if="noteTabs.length" :tabs="noteTabs" :active-path="activeNotePath ?? ''" :busy="tabClosing || noteOperationBusy" @select="(path) => void handleSelectNote(path)" @close="(path) => void closeNoteTab(path)">
              <template #actions><NoteToolbar inline :panel-open="panelOpen" @toggle-panel="panelOpen = !panelOpen" /></template>
            </NoteTabs>
            <NoteToolbar v-else :panel-open="panelOpen" @toggle-panel="panelOpen = !panelOpen" />
            <div class="flex min-h-0 flex-1 items-center justify-center text-[13px] text-ink-3">选择或创建一篇笔记</div>
          </template>
        </template>
      </main>

      <aside
        class="qc-drawer-right shrink-0 overflow-hidden border-l border-hairline bg-bg-side transition-[width] duration-200 max-lg:fixed max-lg:inset-y-0 max-lg:right-0 max-lg:z-40 max-lg:shadow-xl"
        id="note-card-panel"
        :inert="!panelOpen"
        v-show="!agentState.open && !reviewSession.open && !typingSession.open"
        :class="panelOpen ? 'w-[300px]' : 'w-0 border-l-0'"
      >
        <div class="h-full w-[300px]">
          <NoteSidePanel
            v-if="activeNote"
            :cards="activeNoteCards"
            :content="activeDocumentKind === 'markdown' ? activeNoteContent : ''"
            :active-card-id="activeCardId"
            :viewport-offset="viewportOffset"
            :backlinks="backlinks"
            :word-group="activeDocumentKind === 'wordGroup'"
            :card-deck="activeDocumentKind === 'cardDeck'"
            @edit-card="editCard"
            :confirm="askConfirm"
            @add-card="openCardEditor(activeNoteCards[0]?.kind ?? 'qa')"
            @open-ai-split="openAiSplit"
            @start-review="() => void startReviewCurrent()"
            @start-typing="() => void startTypingCurrent()"
            @jump="jumpToHeading"
            @open-backlink="(path, line) => void openBacklink(path, line)"
          />
        </div>
      </aside>
      <!-- 中窄窗口右栏改为抽屉，避免两侧栏同时挤压正文。 -->
      <div v-if="panelOpen && !agentState.open && !reviewSession.open && !typingSession.open" class="fixed inset-0 z-30 bg-ink/30 lg:hidden" @click="panelOpen = false" />
    </div>

    <StatusBar
      :vault-name="vaultName"
      :word-count="wordCount"
      :word-unit="wordUnit"
      :selection-count="activeDocumentKind === 'markdown' ? editorMetrics.selectionCount : 0"
      :cursor-line="activeDocumentKind === 'markdown' ? editorMetrics.line : 0"
      :cursor-col="activeDocumentKind === 'markdown' ? editorMetrics.col : 0"
      :show-reading-time="activeDocumentKind === 'markdown' && Boolean(activeNote)"
      :due-count="studyStats.dueCount"
      :note-title="activeNote?.title ?? ''"
      :dark="theme === 'dark'"
      :mcp-status="mcpStatus"
      @toggle-theme="toggleTheme"
      @open-mcp="openSettings('mcp')"
    />

    <AgentDiff v-if="agentState.change" :change="agentState.change" :busy="agentState.run?.state === 'running' || noteOperationBusy"
      @close="agentState.change = null" @undo="agent.undo" @note="(path) => { agentState.change = null; void agent.action('note', path); }" />
    <CommandPalette
      v-if="paletteOpen"
      :notes="notes"
      @close="paletteOpen = false"
      @select-note="(path) => { void handleSelectNote(path); paletteOpen = false; }"
      @select-card="(notePath, cardId) => { void handleSelectNote(notePath); focusCardInPanel(cardId); paletteOpen = false; }"
      @run-action="runCommand"
    />

    <QuickCapture
      v-if="captureOpen"
      :folders="folderList"
      @close="captureOpen = false"
      @create="(title, folder, body) => void submitQuickCapture(title, folder, body)"
    />

    <SettingsOverlay
      v-if="settingsOpen"
      ref="settingsOverlayRef"
      :theme="theme"
      :font-size="fontSize"
      :editor-line-width="editorLineWidth"
      :editor-font-family="editorFontFamily"
      :vault-path="vaultPath ?? ''"
      :providers="providers"
      :active-provider-id="activeProviderId"
      :vault-status="vaultStatus"
      :ai-grading-enabled="aiGradingEnabled"
      :review-limits="reviewLimits"
      :voice-settings="voiceSettings"
      :mcp-settings="mcpSettings"
      :mcp-status="mcpStatus"
      :mcp-busy="mcpBusy"
      :permanent-delete="permanentDelete"
      :update-links-on-rename="updateLinksOnRename"
      :attachment-folder="vaultConfig.attachmentFolder"
      :attachment-folder-saving="attachmentFolderSaving"
      :attachment-folder-status="attachmentFolderStatus"
      :data-locations="dataLocations"
      :vault-archive-busy="vaultArchiveBusy"
      :initial-section="settingsSection"
      @close="settingsOpen = false; settingsSection = null"
      @update-theme="(next) => setTheme(next)"
      @update-font-size="(size) => void runSettingAction(() => setFontSize(size))"
      @update-editor-line-width="(width) => void runSettingAction(() => setEditorLineWidth(width))"
      @update-editor-font-family="(family) => void runSettingAction(() => setEditorFontFamily(family))"
      @change-vault="void handleChangeVault()"
      @set-active-provider="(id) => void runSettingAction(() => setActiveProvider(id))"
      @set-vault-password="(password, done) => void handleSetVaultPassword(password, done)"
      @update-ai-grading="(enabled) => void runSettingAction(() => setAiGradingEnabled(enabled))"
      @save-review-limits="(limits) => void handleSaveReviewLimits(limits)"
      @save-voice-settings="(settings) => void handleSaveVoiceSettings(settings)"
      @save-mcp-settings="(settings) => void handleSaveMcpSettings(settings)"
      @start-mcp="() => void handleStartMcp()"
      @stop-mcp="() => void handleStopMcp()"
      @regenerate-mcp-token="() => void handleRegenerateMcpToken()"
      @copy-mcp-config="(target) => void handleCopyMcpConfig(target)"
      @update-permanent-delete="(enabled) => void runSettingAction(() => setPermanentDelete(enabled))"
      @update-links-on-rename="(enabled) => void runSettingAction(() => setUpdateLinksOnRename(enabled))"
      @save-attachment-folder="(folder) => void runSettingAction(() => setAttachmentFolder(folder))"
      @reveal-data-folder="(target) => void handleRevealDataFolder(target)"
      @import-vault-archive="void importVaultArchive()"
      @export-vault-archive="void exportVaultArchive()"
    />

    <!-- Agent 调用视频转笔记但缺少登录或转写配置时的引导弹窗；无引导内容时组件自身不渲染。 -->
    <AgentVideoGuidance :guidance="agentState.videoGuidance" @dismiss="dismissVideoGuidance" @confirm="handleVideoGuidanceConfirm" />

    <AiSplitDialog
      v-if="aiSplit.open"
      :state="aiSplit"
      :provider-configured="providerConfigured"
      @close="closeAiSplit"
      @open-settings="() => { closeAiSplit(); settingsOpen = true; }"
      @start="startAiSplit"
      @stop="stopAiSplit"
      @scope="setAiSplitScope"
      @count="setAiSplitCount"
      @toggle="toggleAiDraft"
      @remove="removeAiDraft"
      @adopt="handleAiSplitAdopt"
    />

    <CardEditor
      v-if="cardEditor.open"
      :kind="cardEditor.kind"
      :editing-id="cardEditor.editingId"
      :front="cardEditor.front"
      :back="cardEditor.back"
      :detail="cardEditor.detail"
      :example="cardEditor.example"
      :rubric="cardEditor.rubric"
      :busy="cardSaving"
      :has-source="Boolean(cardEditor.source)"
      @reselect-source="reselectCardSource"
      @close="cardEditor.open = false"
      @save="(draft) => void handleCardEditorSave(draft)"
    />

    <ToastHost :message="toastMessage" />
  </div>
  <!-- 确认框必须挂在所有视图之外：Android 启动页的 ZIP 导入也要等待用户确认，否则 Promise 永不 settle。 -->
  <ConfirmDialog v-if="confirmRequest" open :danger="confirmRequest.danger !== false" :title="confirmRequest.title" :body="confirmRequest.body"
    :confirm-label="confirmRequest.confirmLabel" @confirm="settleConfirm(true)" @cancel="settleConfirm(false)" />
</template>
