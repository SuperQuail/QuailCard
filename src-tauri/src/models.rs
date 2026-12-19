mod generation;
pub use crate::agent_models::*;
pub use generation::*;

mod providers;
pub use providers::*;

mod practice;
pub use practice::*;

/// OpenAI 订阅登录供应商的稳定子类型。
pub const OPENAI_SUBSCRIPTION_PROVIDER_TYPE: &str = "openai_subscription";
/// OpenAI 订阅登录内置供应商的稳定标识。
pub const OPENAI_SUBSCRIPTION_PROVIDER_ID: &str = "openai_subscription";
/// OpenAI 订阅请求不会被用户配置覆盖的固定端点。
pub const OPENAI_SUBSCRIPTION_ENDPOINT: &str = "https://chatgpt.com/backend-api/codex/responses";
/// 内置 DeepSeek 供应商的稳定标识（置顶、不可删除，API 地址锁定官方端点）。
pub const DEEPSEEK_PROVIDER_ID: &str = "deepseek";
/// 内置 DeepSeek 供应商的固定官方 OpenAI 协议端点。
pub const DEEPSEEK_ENDPOINT: &str = "https://api.deepseek.com";
/// 内置 DeepSeek 供应商的固定官方 Anthropic 协议端点。
pub const DEEPSEEK_ANTHROPIC_ENDPOINT: &str = "https://api.deepseek.com/anthropic";
use serde::{Deserialize, Serialize};

// ============================================================
// 笔记与卡片
// ============================================================

/// 笔记摘要：对应 Vault 中的一个 .md 文件。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub path: String,
    pub title: String,
    pub tags_json: String,
    /// frontmatter 里声明的别名；双链解析与补全都用它，且与标题同等可解析。
    pub aliases: Vec<String>,
    pub card_count: i64,
    pub due_count: i64,
    pub mtime: i64,
}

/// 改名结果：除新路径外，回报被联动改写链接的笔记，便于前端刷新已打开的标签。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameOutcome {
    /// 重命名后的实际路径（父目录已存在时可能与请求不同）。
    pub path: String,
    /// 正文里指向它的链接被改写的笔记路径。
    pub updated_notes: Vec<String>,
    /// 改写失败的笔记路径；文件改名本身不回滚，这些笔记里的旧链接会失效。
    pub failed_notes: Vec<String>,
}

/// 反链条目：一篇笔记正文里指向当前笔记的一处引用。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backlink {
    /// 引用方笔记的 Vault 相对路径。
    pub source_path: String,
    /// 引用方笔记标题，前端直接展示，不必再查索引。
    pub source_title: String,
    /// 链接所在行号，从 1 开始；点击反链时用它定位。
    pub line: usize,
    /// 该行去首尾空白后的预览文本。
    pub snippet: String,
}

/// 读取到的笔记文件内容。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteFile {
    pub path: String,
    pub title: String,
    pub content: String,
    /// 磁盘修改时间（秒），用于检测外部修改。
    pub mtime: i64,
}

/// 当前 Vault 独立保存的文件附件配置。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultConfig {
    pub attachment_folder: String,
}

/// 导入笔记图片附件时使用的完整输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportNoteAttachmentInput {
    pub note_path: String,
    pub file_name: String,
    pub mime_type: String,
    pub data_base64: String,
}

/// 导入成功后可直接写入 Markdown 的相对图片路径。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedAttachment {
    pub markdown_path: String,
}

/// 从笔记中的 Markdown 图片来源读取附件。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadNoteAttachmentInput {
    pub note_path: String,
    pub source: String,
}

/// 经实际文件签名验证后返回的图片载荷。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentImage {
    pub mime_type: String,
    pub data_base64: String,
}

/// 保存笔记文件的输入：内容写盘并同步索引。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveNoteInput {
    pub path: String,
    pub content: String,
}

/// 复习队列中的卡片。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCard {
    pub revision: u64,
    pub id: String,
    pub note_path: String,
    pub source_ref: String,
    pub source: Option<CardSource>,
    pub kind: String,
    pub front: String,
    pub back: String,
    pub detail: String,
    pub example: String,
    pub aliases: Vec<String>,
    pub rubric_points: Vec<String>,
    /// new / learning / review / relearning
    pub state: String,
    pub version: i64,
}

mod card_source;
pub use card_source::CardSource;

/// 卡片面板展示的单张卡片及调度状态。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteCard {
    pub id: String,
    pub status: String,
    pub revision: u64,
    pub note_path: String,
    pub source_ref: String,
    pub source: Option<CardSource>,
    pub kind: String,
    pub front: String,
    pub back: String,
    pub detail: String,
    pub example: String,
    pub aliases: Vec<String>,
    pub rubric_points: Vec<String>,
    pub position: i64,
    pub scheduler_phase: String,
    pub due_at: i64,
    pub interval_days: i64,
    pub total_reviews: i64,
    pub version: i64,
}

/// 保存或更新单张卡片的输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardInput {
    pub id: Option<String>,
    pub note_path: String,
    pub source_ref: Option<String>,
    pub source: Option<CardSource>,
    pub kind: String,
    pub front: String,
    pub back: String,
    pub detail: Option<String>,
    pub example: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub rubric: Vec<String>,
}

/// 听写判定的输入。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationInput {
    pub card_id: String,
    pub answer: String,
}

/// 听写判定的结果。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationResult {
    pub correct: bool,
    pub expected: String,
    pub aliases: Vec<String>,
}

/// 全文搜索的笔记命中。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

/// 全文搜索的卡片命中。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardHit {
    pub card_id: String,
    pub note_path: String,
    pub front: String,
    pub snippet: String,
}

/// 全局搜索的合并结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub notes: Vec<NoteHit>,
    pub cards: Vec<CardHit>,
}

// ============================================================
// 复习
// ============================================================

/// 用户对普通学习卡的评分。
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRating {
    Again,
    Hard,
    Good,
}

impl ReviewRating {
    /// 返回持久化使用的评分字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::Hard => "hard",
            Self::Good => "good",
        }
    }
}

/// 提交复习结果的幂等输入。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitReviewInput {
    pub card_id: String,
    pub rating: ReviewRating,
    pub expected_version: i64,
    pub idempotency_key: String,
}

/// 自评命令携带可选作答，内部仅评分调用仍复用原提交类型。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnsweredReviewInput {
    pub expected_revision: Option<u64>,
    #[serde(flatten)]
    pub review: SubmitReviewInput,
    pub user_answer: Option<String>,
    pub duration_ms: Option<u64>,
}

/// 撤回最近一次复习提交的输入：按幂等键精准匹配，防止误删更早历史。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoReviewInput {
    pub card_id: String,
    pub idempotency_key: String,
}

/// 调整最近一次复习评分的输入：用于 AI 判定后人机协同改档，保留 AI 判定原文。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideReviewRatingInput {
    pub card_id: String,
    pub idempotency_key: String,
    pub rating: ReviewRating,
}

/// 提交评分后的最新调度状态。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewProgress {
    pub due_at: i64,
    pub interval_days: i64,
    pub repetitions: i64,
    pub lapses: i64,
    pub total_reviews: i64,
    pub version: i64,
    pub scheduler_phase: String,
    pub stability: Option<f64>,
    pub difficulty: f64,
}

/// AI 问答提交的独立请求。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateAnswerInput {
    pub expected_revision: Option<u64>,
    pub duration_ms: Option<u64>,
    pub card_id: String,
    pub user_answer: String,
    pub expected_version: i64,
    pub idempotency_key: String,
    #[serde(default)]
    pub practice: bool,
}

/// AI 判定所需且只从数据库读取的卡片上下文。
#[derive(Debug)]
pub struct AiEvaluationContext {
    pub schedule_version: i64,
    pub card_version: u64,
    pub question: String,
    pub reference_answer: String,
    pub rubric_points: Vec<String>,
}

/// 单题 AI 判定及已提交的调度结果。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiEvaluationResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_points: Option<Vec<String>>,
    pub is_correct: bool,
    pub feedback: String,
    pub missing_points: Vec<String>,
    pub suggested_answer: String,
    pub progress: Option<ReviewProgress>,
}

// ============================================================
// 生成与启动数据
// ============================================================

/// 应用启动时一次返回的基础数据。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapData {
    pub notes: Vec<NoteSummary>,
    pub providers: Vec<ProviderSummary>,
    pub active_provider_id: String,
    pub study_stats: StudyStats,
    pub font_size: String,
    /// 编辑器行宽档位：comfortable（护眼窄栏）或 wide（宽屏）。
    pub editor_line_width: String,
    /// 编辑器正文字体：serif（衬线）或 sans（无衬线）。
    pub editor_font_family: String,
    pub vault_path: Option<String>,
    pub recent_vaults: Vec<String>,
    pub ai_grading_enabled: bool,
    /// 单词卡默认复习模式：dictation / recognition。
    pub vocab_review_mode: String,
    /// 删除笔记时是否跳过回收站直接永久删除。
    pub permanent_delete: bool,
    /// 改名/移动笔记时是否自动改写其他笔记里的双链。
    pub update_links_on_rename: bool,
    /// 打字背诵偏好：每词重复遍数与每页单词数。
    pub practice_settings: PracticeSettings,
    /// 每日复习上限偏好（防复习雪崩）。
    pub review_limits: ReviewLimits,
    /// 语音识别与模拟面试语音偏好。
    pub voice_settings: VoiceSettings,
    /// 本机 MCP 服务配置。
    pub mcp_settings: McpSettings,
    /// 运行平台：android 或 desktop；由编译目标决定。
    pub platform: AppPlatform,
}

/// 运行平台标识：由编译目标决定，前端据此关闭 Android 暂不支持的能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AppPlatform {
    Android,
    Desktop,
}

impl AppPlatform {
    /// 按编译目标识别当前平台：Android 产物为 Android，其余桌面目标为 Desktop。
    pub fn current() -> Self {
        if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::Desktop
        }
    }

    /// 是否为 Android：删除策略与桌面专属入口统一按此收敛。
    pub fn is_android(self) -> bool {
        matches!(self, Self::Android)
    }
}

/// 本机 MCP 服务配置；持久化于 settings.toml，缺字段时安全取默认值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct McpSettings {
    /// 打开或切换 Vault 时是否自动启动本机 MCP 服务。
    pub auto_start: bool,
    /// 监听的本机回环端口（127.0.0.1:<port>）。
    pub port: u16,
    /// 是否要求请求携带 Bearer Token 鉴权（默认开启）。
    pub require_auth: bool,
}

impl Default for McpSettings {
    /// 默认自动启动、监听 27182 端口并开启本机 Bearer Token 鉴权。
    fn default() -> Self {
        Self {
            auto_start: true,
            port: Self::DEFAULT_PORT,
            require_auth: true,
        }
    }
}

impl McpSettings {
    /// 默认监听端口（本机回环）。
    pub const DEFAULT_PORT: u16 = 27182;
    /// 允许配置的最小非特权端口。
    pub const MIN_PORT: u16 = 1024;
    /// 允许配置的最大端口。
    pub const MAX_PORT: u16 = 65535;

    /// 校验端口范围，避免绑定特权端口。
    pub fn is_valid(&self) -> bool {
        (Self::MIN_PORT..=Self::MAX_PORT).contains(&self.port)
    }

    /// 读取时将手改越界的端口归一化回默认端口，防止阻断启动。
    pub fn normalized(&self) -> Self {
        Self {
            auto_start: self.auto_start,
            port: if self.is_valid() {
                self.port
            } else {
                Self::DEFAULT_PORT
            },
            require_auth: self.require_auth,
        }
    }
}

/// 本机 MCP 服务运行态快照；不包含任何 Token 明文。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    /// 服务是否正在监听本机端口。
    pub running: bool,
    /// 监听端点 URL，例如 `http://127.0.0.1:27182/mcp`。
    pub endpoint: Option<String>,
    /// 当前绑定的知识库简化路径；未绑定时为 None。
    pub bound_vault: Option<String>,
    /// 当前是否开启 Bearer Token 鉴权。
    pub auth_enabled: bool,
    /// 最近一次启动失败的安全错误说明。
    pub error: Option<String>,
}

/// 一键复制到剪贴板的外部客户端配置格式目标。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpClientConfigTarget {
    /// 通用 Streamable HTTP 客户端配置片段（Cursor / Antigravity 等）。
    Generic,
    /// Claude Code `claude mcp add` 命令或 JSON 配置。
    ClaudeCode,
    /// 仅复制端点 URL。
    EndpointOnly,
}

/// 每日复习上限偏好：0 表示不限制。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewLimits {
    pub daily_new_limit: u32,
    pub daily_review_limit: u32,
}

impl Default for ReviewLimits {
    /// 默认每日新卡 25 张、总复习 150 张。
    fn default() -> Self {
        Self {
            daily_new_limit: 25,
            daily_review_limit: 150,
        }
    }
}

impl ReviewLimits {
    /// 上限合法范围：0 表示关闭限制，最大 9999。
    pub const MAX_LIMIT: u32 = 9999;

    pub fn is_valid(&self) -> bool {
        self.daily_new_limit <= Self::MAX_LIMIT && self.daily_review_limit <= Self::MAX_LIMIT
    }

    pub fn clamped(&self) -> Self {
        Self {
            daily_new_limit: self.daily_new_limit.min(Self::MAX_LIMIT),
            daily_review_limit: self.daily_review_limit.min(Self::MAX_LIMIT),
        }
    }
}

/// 组卷筛选条件：支持按目录/标签/题型组卷，以及正常到期、顽固错题、考前突击三种模式。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewQueueFilter {
    pub folder: Option<String>,
    pub tag: Option<String>,
    pub note_path: Option<String>,
    pub kinds: Vec<String>,
    /// 多文档和卡片身份取交集，空列表表示未附加该条件。
    pub paths: Vec<String>,
    pub card_ids: Vec<String>,
    pub limit: Option<usize>,
    pub order: Option<String>,
    /// 兼容原组卷模式和 Agent 自定义模式。
    pub mode: String,
    /// 仅 mode=due 时生效：按每日新卡/总复习上限截断队列。
    pub apply_daily_limits: bool,
    /// 前端本地时区相对 UTC 的分钟偏移（东八区为 +480），用于按本地自然日计算今日已学。
    pub tz_offset_minutes: i32,
}

impl Default for ReviewQueueFilter {
    fn default() -> Self {
        Self {
            folder: None,
            tag: None,
            note_path: None,
            kinds: Vec::new(),
            paths: Vec::new(),
            card_ids: Vec::new(),
            limit: None,
            order: None,
            mode: "due".to_string(),
            apply_daily_limits: false,
            tz_offset_minutes: 0,
        }
    }
}

/// 热力图单日记录。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeatmapDay {
    pub date: String,
    pub count: i64,
}

/// 学习看板与热力图汇总。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDashboard {
    pub due_count: i64,
    pub total_cards: i64,
    pub today_reviewed: i64,
    pub today_new_learned: i64,
    pub streak_days: i64,
    pub new_count: i64,
    pub learning_count: i64,
    pub young_count: i64,
    pub mature_count: i64,
    pub wrong_count: i64,
    pub daily_new_limit: u32,
    pub daily_review_limit: u32,
    pub heatmap: Vec<HeatmapDay>,
}

/// 学习统计。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyStats {
    pub due_count: i64,
    pub total_cards: i64,
    pub weekly_completion_rate: Option<i64>,
    pub weekly_completed_count: i64,
}

/// 数据位置信息：Vault 内卡片镜像目录与应用配置目录。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataLocations {
    /// 当前 Vault 的卡片数据目录；未打开 Vault 时为 None。
    pub cards_dir: Option<String>,
    /// 应用级配置目录（settings.toml / providers.toml / vault.bin）。
    pub config_dir: String,
}

/// 可在系统文件管理器中打开的数据目录目标。
///
/// 前端只提交目标枚举，路径一律由服务端解析，杜绝任意路径注入。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataFolderTarget {
    Cards,
    Config,
}

/// 外部词表批量导入生成单词组的结果摘要。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordListImportResult {
    pub path: String,
    pub title: String,
    pub imported_count: usize,
    pub enriched_count: usize,
    pub skipped_duplicates: usize,
}

/// 向指定（或默认）单词组追加单个词条的输入，供笔记划词查词一键收入生词本。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendWordGroupEntryInput {
    /// 目标 .qword 相对路径；为空时自动定位或新建默认「生词本.qword」。
    pub target_path: Option<String>,
    /// 未指定 target_path 时默认生词本所在目录（空串表示 Vault 根目录）。
    #[serde(default)]
    pub folder: String,
    pub word: String,
    #[serde(default)]
    pub phonetic: String,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub example: String,
}

/// 向单词组追加单个词条的结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendWordGroupResult {
    pub path: String,
    pub title: String,
    pub added: bool,
    pub duplicate: bool,
}

// ============================================================
// 语音模拟面试（ASR / TTS / 追问）
// ============================================================

/// 语音口述与模拟面试偏好；持久化于 settings.toml，容忍缺字段与旧文件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    /// 语音识别引擎：deepseek（在线，默认）或 local_whisper（本地离线）。
    pub asr_engine: String,
    /// 独立绑定的语音识别供应商 ID；为空时自动匹配已配置的 DeepSeek 供应商。
    pub asr_provider_id: Option<String>,
    /// 语音转写完成后是否自动提交 AI 判定（默认关闭，方便先检查微调文本）。
    pub auto_submit_after_voice: bool,
    /// 是否启用面试官语音读题（DeepSeek TTS）。
    pub tts_enabled: bool,
}

impl Default for VoiceSettings {
    /// 默认优先走 DeepSeek 在线语音识别，自动匹配供应商，转写后留待确认。
    fn default() -> Self {
        Self {
            asr_engine: "deepseek".to_string(),
            asr_provider_id: None,
            auto_submit_after_voice: false,
            tts_enabled: false,
        }
    }
}

impl VoiceSettings {
    /// 校验语音设置枚举与绑定供应商标识边界。
    pub fn is_valid(&self) -> bool {
        let engine_ok = matches!(self.asr_engine.as_str(), "deepseek" | "local_whisper");
        let provider_ok = self
            .asr_provider_id
            .as_deref()
            .is_none_or(|id| id.chars().count() <= 128);
        engine_ok && provider_ok
    }

    /// 归一化读取值，异常手改配置安全回退默认引擎。
    pub fn normalized(&self) -> Self {
        let asr_engine = match self.asr_engine.as_str() {
            "deepseek" | "local_whisper" => self.asr_engine.clone(),
            _ => "deepseek".to_string(),
        };
        let asr_provider_id = self
            .asr_provider_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty() && id.chars().count() <= 128)
            .map(str::to_string);
        Self {
            asr_engine,
            asr_provider_id,
            auto_submit_after_voice: self.auto_submit_after_voice,
            tts_enabled: self.tts_enabled,
        }
    }
}

/// 语音转文字输入：前端提交 16kHz PCM WAV 或 Ogg Opus 的 Base64 字节流。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeVoiceInput {
    pub audio_base64: String,
    pub mime_type: String,
    /// 可选术语提示（供本地 Whisper 提高专有名词命中率）。
    #[serde(default)]
    pub hint_prompt: Option<String>,
}

/// 语音转文字结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeVoiceResult {
    pub text: String,
    pub duration_ms: Option<u64>,
    pub engine: String,
}

/// 面试官语音读题输入（DeepSeek TTS）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterviewTtsInput {
    pub text: String,
}

/// 笔记或划选文本语音朗读输入（DeepSeek TTS）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextTtsInput {
    pub text: String,
}

/// 一轮已完成的面试官追问历史（仅内存态，不写盘）。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterviewFollowUpTurn {
    pub question: String,
    pub user_answer: String,
    pub feedback: String,
}

/// 发起或回答面试官追问的输入。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterviewFollowUpInput {
    pub card_id: String,
    pub initial_answer: String,
    #[serde(default)]
    pub missing_points: Vec<String>,
    #[serde(default)]
    pub history: Vec<InterviewFollowUpTurn>,
    /// 为 None 时生成下一道追问；为 Some 时点评当前追问回答。
    #[serde(default)]
    pub follow_up_answer: Option<String>,
    /// 点评模式必填：当前被回答的追问问题原文。
    #[serde(default)]
    pub current_follow_up_question: Option<String>,
}

/// 面试官追问或追问点评的返回结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InterviewFollowUpResult {
    /// question（生成追问）或 feedback（点评追问作答）。
    pub mode: String,
    pub follow_up_question: String,
    pub focus_point: String,
    pub feedback: String,
    pub is_solid: Option<bool>,
    pub suggested_answer: String,
}

/// Android 应用专属 Vault 是否已经存在。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidVaultState {
    pub has_vault: bool,
}

/// 选中并校验过的导入归档预览；token 是一次性确认凭证，不是文件路径。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportPreview {
    pub token: String,
    pub source_name: String,
    pub entry_count: u64,
    pub file_count: u64,
    pub total_bytes: u64,
    pub has_quailcard: bool,
    pub legacy_layout: bool,
}

/// Android Vault 导出 zip 的结果摘要。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultExportResult {
    pub file_name: String,
    pub bytes: u64,
    pub entries: u64,
}
