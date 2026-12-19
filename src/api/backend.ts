import { invoke } from "@tauri-apps/api/core";
import type {
  AndroidVaultState,
  AiEvaluationResult,
  AdoptCardsInput,
  AdoptCardsResult,
  AppendWordGroupEntryInput,
  AppendWordGroupResult,
  AttachmentImage,
  Backlink,
  BootstrapData,
  CardInput,
  ConnectionTestResult,
  DataFolderTarget,
  DataLocations,
  DictionaryEntry,
  DictationResult,
  EditorFontFamilyId,
  EditorLineWidthId,
  FontSizeId,
  GenerationInput,
  GenerationResult,
  GenerationTaskStart,
  GenerationTaskStatus,
  ImportNoteAttachmentInput,
  ImportedAttachment,
  InterviewFollowUpInput,
  InterviewFollowUpResult,
  McpClientConfigTarget,
  McpSettings,
  McpStatus,
  NoteCard,
  NoteFile,
  NoteSummary,
  OpenAiLoginStart,
  OpenAiLoginStatus,
  PracticeSettings,
  ProviderInput,
  ProviderSummary,
  ReviewCard,
  ReviewLimits,
  ReviewProgress,
  ReviewQueueFilter,
  RenameOutcome,
  ReviewRating,
  SearchResult,
  StudyDashboard,
  StudyStats,
  TranscribeVoiceInput,
  TranscribeVoiceResult,
  VaultStatus,
  VaultConfig,
  VaultExportResult,
  VaultImportPreview,
  VocabReviewMode,
  VoiceSettings,
  WordListImportResult,
} from "../domain/types";

/** 判断当前是否运行在 Tauri WebView 内。 */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/**
 * 统一命令调用：Tauri 环境走 IPC，浏览器环境回退内存演示。
 *
 * 契约：`call` 保持与后端命令同名同参，前端用例只依赖本文件导出函数，
 * 不关心底层是 IPC 还是演示实现。
 *
 * 说明：演示后端已移至 src/dev/mockBackend/，这里用动态 import 按需加载，
 * 避免 Tauri 生产构建把演示代码打进主包。
 */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri()) {
    return invoke<T>(command, args);
  }
  const mock = await import("../dev/mockBackend");
  return mock.call<T>(command, args);
}

/** 从后端错误对象中提取用户可读消息。 */
export function resolveErrorMessage(error: unknown): string {
  if (typeof error === "object" && error !== null && "message" in error) {
    return String(error.message);
  }
  return String(error);
}

/** 选择 Vault 根目录并重建索引。 */
export function openVault(path: string): Promise<string> {
  return call<string>("open_vault", { path });
}

/** 离开当前 Vault：停止 MCP 服务并清空后端索引缓存。 */
export function closeVault(): Promise<void> {
  return call<void>("close_vault");
}

/** 查询当前 Vault 根目录。 */
export function getVaultPath(): Promise<string | null> {
  return call<string | null>("get_vault_path");
}

/** 查询 Android 应用专属 Vault 是否存在（启动页据它决定新建/导入/打开）。 */
export function getAndroidVaultState(): Promise<AndroidVaultState> {
  return call<AndroidVaultState>("get_android_vault_state");
}

/** 在 Android 应用专属目录新建空白 Vault 并打开。 */
export function createAndroidVault(): Promise<string> {
  return call<string>("create_android_vault");
}

/** 打开已存在的 Android 应用专属 Vault。 */
export function openAndroidVault(): Promise<string> {
  return call<string>("open_android_vault");
}

/** 选择并校验 Android Vault ZIP，返回预览（用户取消为 null）。 */
export function prepareAndroidVaultImport(): Promise<VaultImportPreview | null> {
  return call<VaultImportPreview | null>("prepare_android_vault_import");
}

/** 确认执行 Android Vault ZIP 导入；allowMissingQuailcard 来自预览后的用户确认。 */
export function confirmAndroidVaultImport(token: string, allowMissingQuailcard: boolean): Promise<string> {
  return call<string>("confirm_android_vault_import", { token, allowMissingQuailcard });
}

/** 取消 Android Vault ZIP 导入并清理缓存。 */
export function cancelAndroidVaultImport(token: string): Promise<void> {
  return call<void>("cancel_android_vault_import", { token });
}

/** 导出 Android Vault ZIP 到系统保存对话框选中的位置（取消为 null）。 */
export function exportAndroidVaultZip(): Promise<VaultExportResult | null> {
  return call<VaultExportResult | null>("export_android_vault_zip");
}

/** 查询应用启动数据。 */
export function getBootstrapData(): Promise<BootstrapData> {
  return call<BootstrapData>("get_bootstrap_data");
}

/** 查询当前 Vault 的附件配置。 */
export function getVaultConfig(): Promise<VaultConfig> {
  return call<VaultConfig>("get_vault_config");
}

/** 保存当前 Vault 的附件目录。 */
export function setAttachmentFolder(attachmentFolder: string): Promise<VaultConfig> {
  return call<VaultConfig>("set_attachment_folder", { attachmentFolder });
}

/** 将图片写入当前 Vault 并返回相对 Markdown 路径。 */
export function importNoteAttachment(input: ImportNoteAttachmentInput): Promise<ImportedAttachment> {
  return call<ImportedAttachment>("import_note_attachment", { input });
}

/** 弹出系统文件选择框导入图片附件；用户取消返回 null。 */
export function pickAndImportNoteImage(notePath: string): Promise<ImportedAttachment | null> {
  return call<ImportedAttachment | null>("pick_and_import_note_image", { notePath });
}

/** 读取当前笔记引用的本地图片。 */
export function readNoteAttachment(notePath: string, source: string): Promise<AttachmentImage> {
  return call<AttachmentImage>("read_note_attachment", { input: { notePath, source } });
}

/** 把笔记内图片作为位图写入系统剪贴板。 */
export function copyNoteAttachmentImage(notePath: string, source: string): Promise<void> {
  return call<void>("copy_note_attachment_image", { notePath, source });
}

/** 另存笔记内图片；返回实际保存路径，用户取消时返回 null。 */
export function saveNoteAttachmentAs(notePath: string, source: string): Promise<string | null> {
  return call<string | null>("save_note_attachment_as", { notePath, source });
}

/** 在系统文件管理器中定位并选中笔记内图片。 */
export function revealNoteAttachment(notePath: string, source: string): Promise<void> {
  return call<void>("reveal_note_attachment", { notePath, source });
}

/** 查询全部笔记摘要。 */
export function listNotes(): Promise<NoteSummary[]> {
  return call<NoteSummary[]>("list_notes");
}

/** 读取笔记文件内容。 */
export function readNote(path: string): Promise<NoteFile> {
  return call<NoteFile>("read_note", { path });
}

/** 保存笔记文件并同步索引。 */
export function writeNote(path: string, content: string): Promise<number> {
  return call<number>("write_note", { input: { path, content } });
}

/** 新建空白笔记文件。 */
export function createNoteFile(folder: string, title: string): Promise<NoteFile> {
  return call<NoteFile>("create_note_file", { folder, title });
}

/** 新建单词组文件；content 是含一个空页的 JSON，标题不带扩展名。 */
export function createWordGroup(folder: string, title: string): Promise<NoteFile> {
  return call<NoteFile>("create_word_group", { folder, title });
}

/** 新建独立卡组文件（.qdeck）；content 是含一张空问答页的 JSON，标题不带扩展名。 */
export function createCardDeck(folder: string, title: string): Promise<NoteFile> {
  return call<NoteFile>("create_card_deck", { folder, title });
}

/** 弹出系统文件框离线导入 TXT/CSV/TSV 词表为 .qword；用户取消返回 null。 */
export function importWordList(folder: string): Promise<WordListImportResult | null> {
  return call<WordListImportResult | null>("import_word_list", { folder });
}

/** 向指定或默认生词本单词组追加单个生词并同步卡片。 */
export function appendWordGroupEntry(input: AppendWordGroupEntryInput): Promise<AppendWordGroupResult> {
  return call<AppendWordGroupResult>("append_word_group_entry", { input });
}

/** 查询内置 ECDICT 词典；未收录返回 null，失败由调用方按静默可手填处理。 */
export function lookupDictionaryWord(word: string): Promise<DictionaryEntry | null> {
  return call<DictionaryEntry | null>("lookup_dictionary_word", { word });
}

/** 新建文件夹。 */
export function createFolder(path: string): Promise<void> {
  return call<void>("create_folder", { path });
}

/** 重命名笔记文件；返回值带上被联动改写链接的笔记，供前端失效对应标签缓存。 */
export function renameNoteFile(oldPath: string, newPath: string): Promise<RenameOutcome> {
  return call<RenameOutcome>("rename_note_file", { oldPath, newPath });
}

/** 设置改名时是否自动更新引用链接；返回后端持久化后的值。 */
export function setUpdateLinksOnRename(enabled: boolean): Promise<boolean> {
  return call<boolean>("set_update_links_on_rename", { enabled });
}

/** 查询指向某篇笔记的全部反链。 */
export function getBacklinks(path: string): Promise<Backlink[]> {
  return call<Backlink[]>("get_backlinks", { path });
}

/** 删除笔记文件及其卡片；`permanent` 由前端按设置显式传入，false 走系统回收站。 */
export function deleteNoteFile(path: string, permanent: boolean): Promise<void> {
  return call<void>("delete_note_file", { path, permanent });
}

/** 重命名文件夹；与单篇改名同构，返回联动改写结果。 */
export function renameFolder(oldPath: string, newPath: string): Promise<RenameOutcome> {
  return call<RenameOutcome>("rename_folder", { oldPath, newPath });
}

/** 删除文件夹及其内容；`permanent` 与单篇删除同语义，必须显式给出策略。 */
export function deleteFolder(path: string, permanent: boolean): Promise<void> {
  return call<void>("delete_folder", { path, permanent });
}

/** 保存或更新单张卡片。 */
export function saveCard(input: CardInput): Promise<NoteCard> {
  const { expectedRevision, ...card } = input;
  return call<NoteCard>("save_card", { input: card, expectedRevision });
}

export interface MaintenancePage {
  items: NoteCard[];
  revision: number;
  hasMore: boolean;
  nextOffset: number | null;
}

/** 按需读取隐藏卡片，完整字段用于预览和恢复。 */
export function listHiddenCards(path: string, status: "archived" | "trashed", offset: number): Promise<MaintenancePage> {
  return call("card_maintenance", {
    name: "list_cards", args: { path, status: [status], detailLevel: "full", limit: 200, offset },
  });
}

type CardTarget = { path: string; cardIds: string[]; expectedRevision?: number };
type MaintenanceRequest =
  | { name: "set_card_status"; args: CardTarget & { status: "active" | "suspended" | "archived" } }
  | { name: "delete_card"; args: CardTarget & ({ mode: "restore" } | { mode: "trash" | "permanent"; confirmDelete: true }) }
  | { name: "undo_card_edit"; args: { path: string; undoId: string } };

/** 仅开放面板使用的操作，删除请求必须携带明确确认。 */
export function maintainCard(request: MaintenanceRequest): Promise<{ undoId?: string | null; revision: number }> {
  return call("card_maintenance", request);
}

/** 普通列表只展示正常和暂停的卡片。 */
export function listNoteCards(notePath: string): Promise<NoteCard[]> {
  return call<NoteCard[]>("list_note_cards", { notePath });
}

/** 采纳 AI 拆卡草稿。 */
export function adoptCards(input: AdoptCardsInput): Promise<AdoptCardsResult> {
  return call<AdoptCardsResult>("adopt_cards", { input });
}

/** 全文搜索笔记与卡片。 */
export function search(query: string): Promise<SearchResult> {
  return call<SearchResult>("search", { query });
}

/** 读取复习队列。 */
export function getReviewQueue(notePath: string | null, includeAll: boolean): Promise<ReviewCard[]> {
  return call<ReviewCard[]>("get_review_queue", { notePath, includeAll });
}

/** 按目录/标签/题型/模式拉取组卷复习队列。 */
export function getFilteredReviewQueue(filter: ReviewQueueFilter): Promise<ReviewCard[]> {
  return call<ReviewCard[]>("get_filtered_review_queue", { filter });
}

/** 查询学习看板汇总与近 12 周热力图数据。 */
export function getStudyDashboard(tzOffsetMinutes: number): Promise<StudyDashboard> {
  return call<StudyDashboard>("get_study_dashboard", { tzOffsetMinutes });
}

/** 保存每日复习上限偏好。 */
export function setReviewLimits(limits: ReviewLimits): Promise<ReviewLimits> {
  return call<ReviewLimits>("set_review_limits", { input: limits });
}

/** 后端权威听写判定。 */
export function checkDictation(cardId: string, answer: string): Promise<DictationResult> {
  return call<DictationResult>("check_dictation", { input: { cardId, answer } });
}

/** 幂等提交评分。 */
export function submitReview(cardId: string, rating: ReviewRating, expectedVersion: number, idempotencyKey: string, durationMs?: number, userAnswer?: string, expectedRevision?: number): Promise<ReviewProgress> {
  return call<ReviewProgress>("submit_review", { input: { cardId, rating, expectedVersion, expectedRevision, idempotencyKey, durationMs, userAnswer } });
}

/** 撤回卡片最近一次匹配幂等键的复习提交。 */
export function undoLastReview(cardId: string, idempotencyKey: string): Promise<ReviewProgress> {
  return call<ReviewProgress>("undo_last_review", { input: { cardId, idempotencyKey } });
}

/** 调整卡片最近一次复习评分（用于 AI 判定后人机协同改档）。 */
export function overrideLastReviewRating(cardId: string, idempotencyKey: string, rating: ReviewRating): Promise<ReviewProgress> {
  return call<ReviewProgress>("override_last_review_rating", { input: { cardId, idempotencyKey, rating } });
}

/** AI 判定单题回答；practice 为 true 时仅作答不改写正式复习排期。 */
export function evaluateAnswer(cardId: string, userAnswer: string, expectedVersion: number, idempotencyKey: string, practice = false, durationMs?: number, expectedRevision?: number): Promise<AiEvaluationResult> {
  const input = practice
    ? { cardId, userAnswer, expectedVersion, expectedRevision, idempotencyKey, practice: true }
    : { cardId, userAnswer, expectedVersion, expectedRevision, idempotencyKey, durationMs };
  return call<AiEvaluationResult>("evaluate_answer", { input });
}

/** 将录音片段转写为文本（由后端按设置分派 DeepSeek ASR 或本地 Whisper）。 */
export function transcribeVoice(input: TranscribeVoiceInput): Promise<TranscribeVoiceResult> {
  return call<TranscribeVoiceResult>("transcribe_voice", { input });
}

/** 调用 DeepSeek TTS 合成面试题朗读音频 Data URL。 */
export function synthesizeInterviewSpeech(text: string): Promise<string> {
  return call<string>("synthesize_interview_speech", { input: { text } });
}

/** 调用 DeepSeek TTS 合成选中文本朗读音频 Data URL。 */
export function synthesizeTextSpeech(text: string): Promise<string> {
  return call<string>("synthesize_text_speech", { input: { text } });
}

/** 在系统默认浏览器中安全打开经白名单校验的外部链接。 */
export function openExternalUrl(url: string): Promise<void> {
  return call<void>("open_external_url", { url });
}

/** 模拟面试官生成二层追问或点评追问回答（不改写卡片排期）。 */
export function interviewFollowUp(input: InterviewFollowUpInput): Promise<InterviewFollowUpResult> {
  return call<InterviewFollowUpResult>("interview_follow_up", { input });
}

/** 保存语音模拟面试设置并回显生效值。 */
export function setVoiceSettings(settings: VoiceSettings): Promise<VoiceSettings> {
  return call<VoiceSettings>("set_voice_settings", { input: settings });
}

/** 查询学习统计。 */
export function getStudyStats(): Promise<StudyStats> {
  return call<StudyStats>("get_study_stats");
}

/** 设置全局字号档位。 */
export function setFontSize(fontSize: FontSizeId): Promise<string> {
  return call<string>("set_font_size", { fontSize });
}

/** 设置编辑器行宽档位（护眼窄栏 / 宽屏）。 */
export function setEditorLineWidth(width: EditorLineWidthId): Promise<EditorLineWidthId> {
  return call<EditorLineWidthId>("set_editor_line_width", { width });
}

/** 设置编辑器正文字体档位（衬线 / 无衬线）。 */
export function setEditorFontFamily(family: EditorFontFamilyId): Promise<EditorFontFamilyId> {
  return call<EditorFontFamilyId>("set_editor_font_family", { family });
}

/** 设置"删除笔记时跳过回收站直接永久删除"。 */
export function setPermanentDelete(enabled: boolean): Promise<boolean> {
  return call<boolean>("set_permanent_delete", { enabled });
}

/** 设置"使用问答时启用AI评分"。 */
export function setAiGradingEnabled(enabled: boolean): Promise<boolean> {
  return call<boolean>("set_ai_grading_enabled", { enabled });
}

/** 设置单词卡默认复习模式。 */
export function setVocabReviewMode(mode: VocabReviewMode): Promise<VocabReviewMode> {
  return call<VocabReviewMode>("set_vocab_review_mode", { mode });
}

/** 保存打字背诵偏好，返回后端实际生效的值。 */
export function setPracticeSettings(settings: PracticeSettings): Promise<PracticeSettings> {
  return call<PracticeSettings>("set_practice_settings", { input: settings });
}

/** 查询供应商列表。 */
export function listProviders(): Promise<ProviderSummary[]> {
  return call<ProviderSummary[]>("list_providers");
}

/** 设置当前活动供应商。 */
export function setActiveProvider(providerId: string): Promise<void> {
  return call<void>("set_active_provider", { providerId });
}

/** 查询保险库状态。 */
export function getVaultStatus(): Promise<VaultStatus> {
  return call<VaultStatus>("get_vault_status");
}

/** 设置保险库密码。 */
export function setVaultPassword(password: string): Promise<VaultStatus> {
  return call<VaultStatus>("set_vault_password", { password });
}

/** 使用活动供应商生成卡片草稿。 */
export function generateCards(input: GenerationInput): Promise<GenerationResult> {
  return call<GenerationResult>("generate_cards", { input });
}

/** 登记生成任务，后续使用任务 ID 查询或停止。 */
export function startGeneration(input: GenerationInput): Promise<GenerationTaskStart> {
  return call<GenerationTaskStart>("start_generation", { input });
}

/** 获取后端真实阶段及终态草稿。 */
export function getGenerationStatus(taskId: string): Promise<GenerationTaskStatus> {
  return call<GenerationTaskStatus>("get_generation_status", { taskId });
}

/** 停止请求保留后端已校验通过的草稿。 */
export function cancelGeneration(taskId: string): Promise<GenerationTaskStatus> {
  return call<GenerationTaskStatus>("cancel_generation", { taskId });
}

/** 读取笔记并同步其索引（检测外部修改后调用）。 */
export function syncNoteIndex(path: string): Promise<number> {
  return call<number>("sync_note_index", { path });
}

/** 查询历史打开的 Vault 路径。 */
export function getRecentVaults(): Promise<string[]> {
  return call<string[]>("get_recent_vaults");
}

/** 重新扫描 Vault 并重建索引。 */
export function rescanVault(): Promise<number> {
  return call<number>("rescan_vault");
}

/** 保存供应商配置。 */
export function saveProvider(input: ProviderInput): Promise<ProviderSummary> {
  return call<ProviderSummary>("save_provider", { input });
}

/** 删除供应商及其凭据。 */
export function deleteProvider(providerId: string): Promise<void> {
  return call<void>("delete_provider", { providerId });
}

/** 测试供应商连接。 */
export function testProvider(input: ProviderInput): Promise<ConnectionTestResult> {
  return call<ConnectionTestResult>("test_provider", { input });
}

/** 启动 OpenAI 登录。 */
export function startOpenAiLogin(providerId: string, mode: "browser" | "device"): Promise<OpenAiLoginStart> {
  return call<OpenAiLoginStart>("start_openai_login", { providerId, mode });
}

/** 查询 OpenAI 登录状态。 */
export function getOpenAiLoginStatus(attemptId: string): Promise<OpenAiLoginStatus> {
  return call<OpenAiLoginStatus>("get_openai_login_status", { attemptId });
}

/** 取消 OpenAI 登录。 */
export function cancelOpenAiLogin(attemptId: string): Promise<OpenAiLoginStatus> {
  return call<OpenAiLoginStatus>("cancel_openai_login", { attemptId });
}

/** 注销 OpenAI 登录。 */
export function logoutOpenAi(providerId: string): Promise<ProviderSummary> {
  return call<ProviderSummary>("logout_openai", { providerId });
}

/** 合成单词发音，返回音频 Data URL。 */
export function synthesizeSpeech(text: string): Promise<string> {
  return call<string>("synthesize_speech", { text });
}

/** 查询卡片数据与应用配置目录的位置信息。 */
export function getDataLocations(): Promise<DataLocations> {
  return call<DataLocations>("get_data_locations");
}

/** 在系统文件管理器中打开数据目录。 */
export function revealDataFolder(target: DataFolderTarget): Promise<void> {
  return call<void>("reveal_data_folder", { target });
}

/** 查询本机 MCP 服务运行态快照。 */
export function getMcpStatus(): Promise<McpStatus> {
  return call<McpStatus>("get_mcp_status");
}

/** 保存本机 MCP 设置并回显生效值。 */
export function setMcpSettings(input: McpSettings): Promise<McpSettings> {
  return call<McpSettings>("set_mcp_settings", { input });
}

/** 手动启动或重启本机 MCP 服务。 */
export function startMcpServer(): Promise<McpStatus> {
  return call<McpStatus>("start_mcp_server");
}

/** 手动停止本机 MCP 服务。 */
export function stopMcpServer(): Promise<McpStatus> {
  return call<McpStatus>("stop_mcp_server");
}

/** 轮换本机 MCP Bearer Token。 */
export function regenerateMcpToken(): Promise<void> {
  return call<void>("regenerate_mcp_token");
}

/** 在后端生成 MCP 客户端配置并直接写入系统剪贴板。 */
export function copyMcpClientConfig(target: McpClientConfigTarget): Promise<void> {
  return call<void>("copy_mcp_client_config", { target });
}

/** Android 返回键到达根层后结束 Activity；调用前前端已 flush 全部草稿。 */
export function exitApp(): Promise<void> {
  return call<void>("exit_app");
}
