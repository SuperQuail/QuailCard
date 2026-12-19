/** 卡片类型：听写、自评问答、AI 判定问答。 */
export type { AgentSession, AgentMessage, AgentInput, AgentRun, AgentChange, AgentMemory } from "./agent";

/** 卡片类型：听写单词、问答、填空（旧数据 ai 继续兼容）。 */
export type CardKind = "vocabulary" | "qa" | "cloze" | "ai";

/** 复习评分。 */
export type ReviewRating = "again" | "hard" | "good";

/** 单词卡复习模式：听写拼写（中/音→英）或认词速刷（英→中）。 */
export type VocabReviewMode = "dictation" | "recognition";

/** 笔记摘要：对应 Vault 中的一个 .md 文件。 */
export interface NoteSummary {
  path: string;
  title: string;
  tagsJson: string;
  /** frontmatter 里声明的别名；双链解析与补全把它和标题同等对待。 */
  aliases: string[];
  cardCount: number;
  dueCount: number;
  mtime: number;
}

/** 改名结果：新路径与联动改写过链接的笔记，供前端刷新已打开的标签。 */
export interface RenameOutcome {
  path: string;
  /** 正文里指向它的链接已被改写的笔记路径。 */
  updatedNotes: string[];
  /** 改写失败的笔记路径；文件改名不回滚，这些笔记里的旧链接会失效。 */
  failedNotes: string[];
}

/** 反链条目：一篇笔记正文里指向当前笔记的一处引用。 */
export interface Backlink {
  sourcePath: string;
  sourceTitle: string;
  /** 链接所在行号，从 1 开始。 */
  line: number;
  /** 该行去首尾空白后的预览文本。 */
  snippet: string;
}

/** 读取到的笔记文件内容。 */
export interface NoteFile {
  path: string;
  title: string;
  content: string;
  /** 磁盘修改时间（秒），用于检测外部修改。 */
  mtime: number;
}

/**
 * 内置 ECDICT 词典条目：lookup_dictionary_word 的返回，未收录时命令返回 null。
 *
 * 契约：与 src-tauri/src/dictionary.rs::DictionaryEntry 同构，字段统一 camelCase；
 * 除 word 外都可能为 null（词典缺列），前端只取音标，其余字段留给后续扩展。
 */
export interface DictionaryEntry {
  word: string;
  phonetic: string | null;
  translation: string | null;
  definition: string | null;
  /** 词性缩写，如 "n." / "adj."。 */
  pos: string | null;
  /** 柯林斯星级，0 表示未收录。 */
  collins: number | null;
  /** 牛津 3000 核心词标记。 */
  oxford: number | null;
  /** 英国国家语料库词频排名。 */
  bnc: number | null;
  /** COCA 词频排名。 */
  frq: number | null;
  /** 词形变化描述。 */
  exchange: string | null;
}

/** 卡片关联的 UTF-16 选区。旧卡可能没有来源关系，读取时保留原值。 */
export interface CardSource {
  from: number;
  to: number;
  excerpt: string;
  prefix: string;
  suffix: string;
  startLine?: number | null;
  endLine?: number | null;
  heading?: string | null;
  blockId?: string | null;
  relation?: "direct" | "derived" | "extended" | "unknown" | null;
  excerptHash?: string | null;
  sourceVersion?: string | null;
  blockHash?: string | null;
}

/** 划词身份与来源，用于验证弹窗期间正文是否改变。 */
export interface CardSelection {
  notePath: string;
  source: CardSource;
}

/** 卡片面板展示的单张卡片及调度状态。 */
export interface NoteCard {
  id: string;
  /** 未升级的旧快照按正常参与复习处理。 */
  status?: "active" | "suspended" | "archived" | "trashed";
  /** 内容版本独立于评分用的 version。 */
  revision?: number;
  notePath: string;
  sourceRef: string;
  source?: CardSource | null;
  kind: CardKind;
  front: string;
  back: string;
  detail: string;
  example: string;
  aliases: string[];
  rubricPoints: string[];
  position: number;
  schedulerPhase: string;
  dueAt: number;
  intervalDays: number;
  totalReviews: number;
  version: number;
}

/** 保存或更新单张卡片的输入。 */
export interface CardInput {
  id?: string | null;
  /** 更新使用打开编辑器时的内容版本，新增省略。 */
  expectedRevision?: number;
  notePath: string;
  sourceRef?: string | null;
  source?: CardSource | null;
  kind: CardKind;
  front: string;
  back: string;
  detail?: string | null;
  example?: string | null;
  aliases?: string[];
  rubric?: string[];
}

/** 复习队列中的卡片。 */
export interface ReviewCard {
  /** 旧会话快照可能没有内容版本。 */
  revision?: number;
  id: string;
  notePath: string;
  sourceRef: string;
  source?: CardSource | null;
  kind: CardKind;
  front: string;
  back: string;
  detail: string;
  example: string;
  aliases: string[];
  rubricPoints: string[];
  state: string;
  version: number;
}

/** 听写判定结果。 */
export interface DictationResult {
  correct: boolean;
  expected: string;
  aliases: string[];
}

/** 提交评分后的最新调度状态。 */
export interface ReviewProgress {
  dueAt: number;
  intervalDays: number;
  repetitions: number;
  lapses: number;
  totalReviews: number;
  version: number;
  schedulerPhase: string;
  stability: number | null;
  difficulty: number;
}

/** AI 判定结果。 */
export interface AiEvaluationResult {
  hitPoints?: string[];
  isCorrect: boolean;
  feedback: string;
  missingPoints: string[];
  suggestedAnswer: string;
  progress: ReviewProgress | null;
}

/** 全文搜索的命中。 */
export interface NoteHit {
  path: string;
  title: string;
  snippet: string;
}

/** 卡片搜索命中。 */
export interface CardHit {
  cardId: string;
  notePath: string;
  front: string;
  snippet: string;
}

/** 全局搜索结果。 */
export interface SearchResult {
  notes: NoteHit[];
  cards: CardHit[];
}

/** 学习统计。 */
export interface StudyStats {
  dueCount: number;
  totalCards: number;
  weeklyCompletionRate: number | null;
  weeklyCompletedCount: number;
}

/**
 * 供应商模型目录中的一项。
 *
 * 契约：id 是真正发给供应商的模型名；name 只用于界面显示。
 * contextWindow / maxOutputTokens 为空表示沿用后端默认（输出上限默认 32768）。
 */
export interface ProviderModel {
  id: string;
  name: string;
  contextWindow: number | null;
  maxOutputTokens: number | null;
}

/** 供应商摘要。 */
export interface ProviderSummary {
  id: string;
  name: string;
  shortCode: string;
  protocol: string;
  model: string;
  /** 模型目录：至少一项，model 指向其中当前使用的那一项。 */
  models: ProviderModel[];
  baseUrl: string;
  hasApiKey: boolean;
  hasCredential: boolean;
  authType: string | null;
  oauthAccountId: string | null;
  providerType: string;
  supportsVision: boolean;
  status: string;
}

/** 打字背诵偏好：每词重复遍数与每页单词数。 */
export interface PracticeSettings {
  repeatsPerWord: number;
  wordsPerPage: number;
}

/** 应用启动数据。 */
export interface BootstrapData {
  notes: NoteSummary[];
  providers: ProviderSummary[];
  activeProviderId: string;
  studyStats: StudyStats;
  fontSize: FontSizeId;
  /** 编辑器行宽档位：护眼窄栏或宽屏。 */
  editorLineWidth?: EditorLineWidthId;
  /** 编辑器正文字体：衬线或无衬线。 */
  editorFontFamily?: EditorFontFamilyId;
  vaultPath: string | null;
  recentVaults: string[];
  aiGradingEnabled: boolean;
  /** 单词卡默认复习模式：dictation / recognition。 */
  vocabReviewMode: VocabReviewMode;
  /** 删除笔记时是否跳过回收站直接永久删除。 */
  permanentDelete: boolean;
  /** 改名/移动笔记时是否自动改写其他笔记里的双链。 */
  updateLinksOnRename: boolean;
  /** 打字背诵偏好：每词重复遍数与每页单词数。 */
  practiceSettings: PracticeSettings;
  /** 每日复习上限偏好（0 表示不限制）。 */
  reviewLimits: ReviewLimits;
  /** 语音识别与模拟面试偏好。 */
  voiceSettings: VoiceSettings;
  /** 本机 MCP 服务配置。 */
  mcpSettings?: McpSettings;
  /** 运行平台；旧后端缺省时前端按 desktop 处理。 */
  platform?: AppPlatform;
}

/** 运行平台标识：android 为 Android 客户端，desktop 为桌面端。 */
export type AppPlatform = "android" | "desktop";

/** 本机 MCP 服务配置。 */
export interface McpSettings {
  autoStart: boolean;
  port: number;
  requireAuth: boolean;
}

/** 本机 MCP 服务运行态快照（不含任何 Token 明文）。 */
export interface McpStatus {
  running: boolean;
  endpoint: string | null;
  boundVault: string | null;
  authEnabled: boolean;
  error: string | null;
}

/** 一键复制到剪贴板的外部客户端配置格式目标。 */
export type McpClientConfigTarget = "generic" | "claude_code" | "endpoint_only";

/** 后端广播的 MCP Vault 外部修改事件载荷。 */
export interface McpVaultChangedEvent {
  kind: "note" | "card" | "memory";
  path?: string | null;
}

/** 语音识别引擎策略枚举。 */
export type AsrEngineId = "deepseek" | "local_whisper";

/** 语音口述与模拟面试偏好。 */
export interface VoiceSettings {
  asrEngine: AsrEngineId;
  asrProviderId: string | null;
  autoSubmitAfterVoice: boolean;
  ttsEnabled: boolean;
}

/** 语音转文字输入。 */
export interface TranscribeVoiceInput {
  audioBase64: string;
  mimeType: string;
  hintPrompt?: string | null;
}

/** 语音转文字结果。 */
export interface TranscribeVoiceResult {
  text: string;
  durationMs: number | null;
  engine: string;
}

/** 一轮已完成的面试官追问历史（仅内存态）。 */
export interface InterviewFollowUpTurn {
  question: string;
  userAnswer: string;
  feedback: string;
}

/** 发起或回答面试官追问的输入。 */
export interface InterviewFollowUpInput {
  cardId: string;
  initialAnswer: string;
  missingPoints: string[];
  history: InterviewFollowUpTurn[];
  followUpAnswer?: string | null;
  currentFollowUpQuestion?: string | null;
}

/** 面试官追问或追问点评结果。 */
export interface InterviewFollowUpResult {
  mode: "question" | "feedback" | string;
  followUpQuestion: string;
  focusPoint: string;
  feedback: string;
  isSolid: boolean | null;
  suggestedAnswer: string;
}

/** 每日复习上限偏好：0 表示关闭限制。 */
export interface ReviewLimits {
  dailyNewLimit: number;
  dailyReviewLimit: number;
}

/** 复习队列筛选模式：今日到期 / 顽固错题 / 考前突击全刷。 */
export type ReviewQueueMode = "due" | "wrong" | "cram" | "today" | "notes" | "cards" | "weak" | "new" | "random";

/** 组卷筛选条件。 */
export interface ReviewQueueFilter {
  folder?: string | null;
  tag?: string | null;
  notePath?: string | null;
  kinds?: string[];
  mode: ReviewQueueMode;
  paths?: string[];
  cardIds?: string[];
  limit?: number;
  order?: "default" | "difficulty" | "due" | "weak" | "random" | "source" | "input";
  applyDailyLimits?: boolean;
  tzOffsetMinutes?: number;
}

/** 热力图单日记录。 */
export interface HeatmapDay {
  date: string;
  count: number;
}

/** 学习看板与 12 周热力图汇总。 */
export interface StudyDashboard {
  dueCount: number;
  totalCards: number;
  todayReviewed: number;
  todayNewLearned: number;
  streakDays: number;
  newCount: number;
  learningCount: number;
  youngCount: number;
  matureCount: number;
  wrongCount: number;
  dailyNewLimit: number;
  dailyReviewLimit: number;
  heatmap: HeatmapDay[];
}

/** 当前 Vault 的文件级配置。 */
export interface VaultConfig {
  attachmentFolder: string;
}

/** 导入图片附件的命令输入。 */
export interface ImportNoteAttachmentInput {
  notePath: string;
  fileName: string;
  mimeType: string;
  dataBase64: string;
}

/** 导入完成后可写入 Markdown 的相对路径。 */
export interface ImportedAttachment {
  markdownPath: string;
}

/** 读取到的图片附件载荷。 */
export interface AttachmentImage {
  mimeType: string;
  dataBase64: string;
}

/** 界面字号档位。 */
export type FontSizeId = "compact" | "standard" | "comfortable" | "large";

/** 编辑器行宽档位：护眼舒适窄栏（comfortable）或宽屏（wide）。 */
export type EditorLineWidthId = "comfortable" | "wide";

/** 编辑器正文字体档位：衬线（serif）或无衬线（sans）。 */
export type EditorFontFamilyId = "serif" | "sans";

/** 编辑器视图模式：即时预览、纯源码或只读阅读模式。 */
export type EditorViewMode = "live" | "source" | "reading";

/** 数据位置信息：Vault 内卡片目录与应用配置目录。 */
export interface DataLocations {
  cardsDir: string | null;
  configDir: string;
}

/** 可在文件管理器中打开的数据目录目标。 */
export type DataFolderTarget = "cards" | "config";

/** 外部词表批量导入生成单词组的结果摘要。 */
export interface WordListImportResult {
  path: string;
  title: string;
  importedCount: number;
  enrichedCount: number;
  skippedDuplicates: number;
}

/** 向指定（或默认「生词本.qword」）单词组安全追加单个词条的输入。 */
export interface AppendWordGroupEntryInput {
  targetPath?: string | null;
  folder?: string;
  word: string;
  phonetic?: string;
  meaning?: string;
  example?: string;
}

/** 向单词组追加单个词条的结果。 */
export interface AppendWordGroupResult {
  path: string;
  title: string;
  added: boolean;
  duplicate: boolean;
}

/** 主题。 */
export type ThemeId = "light" | "dark";

/** 保险库保护状态。 */
export interface VaultStatus {
  protectionMode: "default" | "password";
  locked: boolean;
}

/** 供应商保存输入。 */
export interface ProviderInput {
  id?: string | null;
  name: string;
  shortCode: string;
  protocol: string;
  /** 当前使用的模型 id，必须是 models 中某一项的 id。 */
  model: string;
  /** 模型目录整表替换；空数组时后端按 model 合成单项。 */
  models: ProviderModel[];
  baseUrl: string;
  supportsVision: boolean;
  apiKey?: string | null;
}

/** 连接测试结果。 */
export interface ConnectionTestResult {
  latencyMs: number;
  provider: ProviderSummary | null;
}

/** OpenAI 登录启动信息。 */
export interface OpenAiLoginStart {
  attemptId: string;
  mode: string;
  url: string;
  userCode: string | null;
}

/** OpenAI 登录状态。 */
export interface OpenAiLoginStatus {
  status: string;
  message: string;
  provider: ProviderSummary | null;
}

/** Android 应用专属 Vault 是否存在。 */
export interface AndroidVaultState {
  hasVault: boolean;
}

/** 已校验待确认的 Android Vault 导入预览；token 为一次性确认凭证。 */
export interface VaultImportPreview {
  token: string;
  sourceName: string;
  entryCount: number;
  fileCount: number;
  totalBytes: number;
  hasQuailcard: boolean;
  legacyLayout: boolean;
}

/** Android Vault ZIP 导出结果摘要。 */
export interface VaultExportResult {
  fileName: string;
  bytes: number;
  entries: number;
}

export type { AdoptCardsInput, AdoptCardsResult, GeneratedCard, GenerationContext, GenerationInput, GenerationResult, GenerationTaskStart, GenerationTaskStatus } from "./generation";
