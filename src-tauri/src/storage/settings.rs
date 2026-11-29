//! settings.toml：界面与行为设置的容错加载与写透。
//!
//! 新增设置一律在对应小节增加可选字段；废弃设置直接删除字段，
//! 下次保存该键即从文件中消失（自清洁），无需任何迁移步骤。

use serde::{Deserialize, Serialize};

use super::{envelope, Storage};
use crate::{
    error::CommandError,
    models::{McpSettings, PracticeSettings, ReviewLimits, VoiceSettings},
    paths,
    video::models::VideoSettings,
};

/// 设置文件名，位于应用配置目录。
pub(crate) const FILE_NAME: &str = "settings.toml";

/// 界面字号支持的四种合法档位。
const SUPPORTED_FONT_SIZES: [&str; 4] = ["compact", "standard", "comfortable", "large"];
/// 界面字号缺失或损坏时的默认档位。
const DEFAULT_FONT_SIZE: &str = "comfortable";
/// 编辑器行宽支持的两种合法档位：护眼窄栏（comfortable）或宽屏（wide）。
const SUPPORTED_LINE_WIDTHS: [&str; 2] = ["comfortable", "wide"];
/// 编辑器行宽默认档位：护眼舒适行宽。
const DEFAULT_LINE_WIDTH: &str = "comfortable";
/// 编辑器正文字体支持的两种合法档位：衬线（serif）或无衬线（sans）。
const SUPPORTED_FONT_FAMILIES: [&str; 2] = ["serif", "sans"];
/// 编辑器正文字体默认档位：沿用既有衬线排版。
const DEFAULT_FONT_FAMILY: &str = "serif";
/// 单词卡默认复习模式：dictation（听写拼写）或 recognition（看英想中认词）。
const SUPPORTED_VOCAB_REVIEW_MODES: [&str; 2] = ["dictation", "recognition"];
const DEFAULT_VOCAB_REVIEW_MODE: &str = "dictation";
/// 历史打开 Vault 的最大记录数量。
const MAX_RECENT_VAULTS: usize = 10;

/// settings.toml 的完整结构；小节即模块，删除小节等于舍弃对应功能状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct SettingsFile {
    /// 信封版本，缺失按当前版本解析。
    pub(crate) format_version: u64,
    /// 界面相关设置。
    pub(crate) ui: UiSettings,
    /// Vault 相关状态。
    pub(crate) vault: VaultSettings,
    /// 文件操作设置。
    pub(crate) files: FileSettings,
    /// 视频转笔记设置。
    pub(crate) video: VideoSettings,
    pub(crate) agent: crate::agent_execution_settings::AgentExecutionSettings,
    /// 打字背诵偏好。
    pub(crate) practice: PracticeSettings,
    /// 每日复习上限偏好。
    pub(crate) review: ReviewLimits,
    /// 语音识别与模拟面试设置。
    pub(crate) voice: VoiceSettings,
    /// 本机 MCP 服务配置。
    pub(crate) mcp: McpSettings,
}

impl Default for SettingsFile {
    /// 缺文件时的默认设置：舒适字号、空历史。
    fn default() -> Self {
        Self {
            format_version: envelope::CURRENT_FORMAT_VERSION,
            ui: UiSettings::default(),
            vault: VaultSettings::default(),
            files: FileSettings::default(),
            video: VideoSettings::default(),
            agent: crate::agent_execution_settings::AgentExecutionSettings::default(),
            practice: PracticeSettings::default(),
            review: ReviewLimits::default(),
            voice: VoiceSettings::default(),
            mcp: McpSettings::default(),
        }
    }
}

/// 界面小节：字号、排版偏好、AI 评分开关与单词复习模式。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct UiSettings {
    /// 界面字号档位。
    pub(crate) font_size: String,
    /// 编辑器行宽档位：comfortable / wide。
    pub(crate) editor_line_width: String,
    /// 编辑器正文字体：serif / sans。
    pub(crate) editor_font_family: String,
    /// 问答卡是否启用 AI 判分。
    pub(crate) ai_grading_enabled: bool,
    /// 单词卡默认复习模式：dictation / recognition。
    pub(crate) vocab_review_mode: String,
}

impl Default for UiSettings {
    /// 缺省使用舒适字号、护眼行宽、衬线字体、关闭 AI 判分、单词默认走听写模式。
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE.to_string(),
            editor_line_width: DEFAULT_LINE_WIDTH.to_string(),
            editor_font_family: DEFAULT_FONT_FAMILY.to_string(),
            ai_grading_enabled: false,
            vocab_review_mode: DEFAULT_VOCAB_REVIEW_MODE.to_string(),
        }
    }
}

/// 文件小节：删除行为与改名联动。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct FileSettings {
    /// 删除时跳过回收站直接永久删除；默认 false 表示走回收站、可还原。
    pub(crate) permanent_delete: bool,
    /// 改名/移动笔记时是否自动改写其他笔记里指向它的双链；默认开启。
    pub(crate) update_links_on_rename: bool,
}

impl Default for FileSettings {
    /// 默认走回收站、改名时联动更新链接：两个都是用户最不容易踩坑的选择。
    fn default() -> Self {
        Self {
            permanent_delete: false,
            update_links_on_rename: true,
        }
    }
}

/// Vault 小节：最近打开路径。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct VaultSettings {
    /// 最近打开的 Vault 绝对路径，最新在前。
    pub(crate) recent_vaults: Vec<String>,
}

impl Storage {
    /// 根请求开始时捕获执行额度，运行中的树不跟随配置变化。
    pub(crate) async fn agent_execution_settings(
        &self,
    ) -> Result<crate::agent_execution_settings::AgentExecutionSettings, CommandError> {
        let settings = self.inner.settings.lock().await.agent.clone();
        settings.validate()?;
        Ok(settings)
    }

    /// 读取持久化的界面字号，缺失或非法时返回默认舒适档。
    pub async fn get_font_size(&self) -> String {
        let stored = self.inner.settings.lock().await.ui.font_size.clone();
        if SUPPORTED_FONT_SIZES.contains(&stored.as_str()) {
            stored
        } else {
            DEFAULT_FONT_SIZE.to_string()
        }
    }

    /// 校验并持久化界面字号档位，非法值直接拒绝。
    pub async fn set_font_size(&self, font_size: &str) -> Result<(), CommandError> {
        if !SUPPORTED_FONT_SIZES.contains(&font_size) {
            return Err(CommandError::validation("不支持的界面字号档位"));
        }
        let mut settings = self.inner.settings.lock().await;
        settings.ui.font_size = font_size.to_string();
        self.persist_settings(&settings)
    }

    /// 读取持久化的编辑器行宽档位，非法值安全回退护眼窄栏。
    pub async fn get_editor_line_width(&self) -> String {
        let stored = self
            .inner
            .settings
            .lock()
            .await
            .ui
            .editor_line_width
            .clone();
        if SUPPORTED_LINE_WIDTHS.contains(&stored.as_str()) {
            stored
        } else {
            DEFAULT_LINE_WIDTH.to_string()
        }
    }

    /// 校验并持久化编辑器行宽档位。
    pub async fn set_editor_line_width(&self, width: &str) -> Result<(), CommandError> {
        if !SUPPORTED_LINE_WIDTHS.contains(&width) {
            return Err(CommandError::validation("不支持的编辑器行宽档位"));
        }
        let mut settings = self.inner.settings.lock().await;
        settings.ui.editor_line_width = width.to_string();
        self.persist_settings(&settings)
    }

    /// 读取持久化的编辑器正文字体档位，非法值安全回退衬线体。
    pub async fn get_editor_font_family(&self) -> String {
        let stored = self
            .inner
            .settings
            .lock()
            .await
            .ui
            .editor_font_family
            .clone();
        if SUPPORTED_FONT_FAMILIES.contains(&stored.as_str()) {
            stored
        } else {
            DEFAULT_FONT_FAMILY.to_string()
        }
    }

    /// 校验并持久化编辑器正文字体档位。
    pub async fn set_editor_font_family(&self, family: &str) -> Result<(), CommandError> {
        if !SUPPORTED_FONT_FAMILIES.contains(&family) {
            return Err(CommandError::validation("不支持的正文字体档位"));
        }
        let mut settings = self.inner.settings.lock().await;
        settings.ui.editor_font_family = family.to_string();
        self.persist_settings(&settings)
    }

    /// 读取"使用问答时启用 AI 评分"设置，默认关闭。
    pub async fn get_ai_grading_enabled(&self) -> Result<bool, CommandError> {
        Ok(self.inner.settings.lock().await.ui.ai_grading_enabled)
    }

    /// 持久化"使用问答时启用 AI 评分"设置。
    pub async fn set_ai_grading_enabled(&self, enabled: bool) -> Result<(), CommandError> {
        let mut settings = self.inner.settings.lock().await;
        settings.ui.ai_grading_enabled = enabled;
        self.persist_settings(&settings)
    }

    /// 读取单词卡默认复习模式，缺失或非法时回退听写模式。
    pub async fn get_vocab_review_mode(&self) -> String {
        let stored = self
            .inner
            .settings
            .lock()
            .await
            .ui
            .vocab_review_mode
            .clone();
        if SUPPORTED_VOCAB_REVIEW_MODES.contains(&stored.as_str()) {
            stored
        } else {
            DEFAULT_VOCAB_REVIEW_MODE.to_string()
        }
    }

    /// 校验并持久化单词卡复习模式，非法值拒绝写入。
    pub async fn set_vocab_review_mode(&self, mode: &str) -> Result<(), CommandError> {
        if !SUPPORTED_VOCAB_REVIEW_MODES.contains(&mode) {
            return Err(CommandError::validation("不支持的单词复习模式"));
        }
        let mut settings = self.inner.settings.lock().await;
        settings.ui.vocab_review_mode = mode.to_string();
        self.persist_settings(&settings)
    }

    /// 读取打字背诵偏好：手改坏的越界值在使用前钳制，不阻断练习入口。
    pub async fn get_practice_settings(&self) -> PracticeSettings {
        self.inner.settings.lock().await.practice.clamped()
    }

    /// 持久化打字背诵偏好；非法值直接拒绝，内存与磁盘都保持不变。
    pub async fn set_practice_settings(
        &self,
        settings: &PracticeSettings,
    ) -> Result<(), CommandError> {
        if !settings.is_valid() {
            return Err(CommandError::validation("打字练习参数超出允许范围"));
        }
        let mut current = self.inner.settings.lock().await;
        let mut next = current.clone();
        next.practice = settings.clone();
        self.persist_settings(&next)?;
        *current = next;
        Ok(())
    }

    /// 读取每日复习上限设置（越界值自动钳制）。
    pub async fn get_review_limits(&self) -> ReviewLimits {
        self.inner.settings.lock().await.review.clamped()
    }

    /// 校验并持久化每日复习上限设置。
    pub async fn set_review_limits(&self, limits: &ReviewLimits) -> Result<(), CommandError> {
        if !limits.is_valid() {
            return Err(CommandError::validation("每日上限超出允许范围（0-9999）"));
        }
        let mut current = self.inner.settings.lock().await;
        let mut next = current.clone();
        next.review = limits.clone();
        self.persist_settings(&next)?;
        *current = next;
        Ok(())
    }

    /// 读取语音识别与模拟面试设置（异常值自动归一化回默认引擎）。
    pub async fn get_voice_settings(&self) -> VoiceSettings {
        self.inner.settings.lock().await.voice.normalized()
    }

    /// 校验并持久化语音识别与模拟面试设置。
    pub async fn set_voice_settings(&self, voice: &VoiceSettings) -> Result<(), CommandError> {
        if !voice.is_valid() {
            return Err(CommandError::validation("语音识别设置无效"));
        }
        let normalized = voice.normalized();
        let mut current = self.inner.settings.lock().await;
        let mut next = current.clone();
        next.voice = normalized;
        self.persist_settings(&next)?;
        *current = next;
        Ok(())
    }

    /// 读取本机 MCP 服务设置（异常端口自动归一化回默认端口）。
    pub async fn get_mcp_settings(&self) -> McpSettings {
        self.inner.settings.lock().await.mcp.normalized()
    }

    /// 校验并持久化本机 MCP 服务设置；非法端口拒绝写入且不改变既有值。
    pub async fn set_mcp_settings(&self, mcp: &McpSettings) -> Result<(), CommandError> {
        if !mcp.is_valid() {
            return Err(CommandError::validation(
                "MCP 端口必须在 1024 到 65535 之间",
            ));
        }
        let mut current = self.inner.settings.lock().await;
        let mut next = current.clone();
        next.mcp = mcp.clone();
        self.persist_settings(&next)?;
        *current = next;
        Ok(())
    }

    /// 读取"删除时跳过回收站"设置，默认关闭。
    pub async fn get_permanent_delete(&self) -> bool {
        self.inner.settings.lock().await.files.permanent_delete
    }

    /// 持久化"删除时跳过回收站"设置。
    pub async fn set_permanent_delete(&self, enabled: bool) -> Result<(), CommandError> {
        let mut settings = self.inner.settings.lock().await;
        settings.files.permanent_delete = enabled;
        self.persist_settings(&settings)
    }

    /// 读取"改名时更新引用链接"设置，默认开启。
    pub async fn get_update_links_on_rename(&self) -> bool {
        self.inner
            .settings
            .lock()
            .await
            .files
            .update_links_on_rename
    }

    /// 持久化"改名时更新引用链接"设置。
    pub async fn set_update_links_on_rename(&self, enabled: bool) -> Result<(), CommandError> {
        let mut settings = self.inner.settings.lock().await;
        settings.files.update_links_on_rename = enabled;
        self.persist_settings(&settings)
    }

    /// 读取历史打开的 Vault 路径列表（最新在前，最多 10 个）。
    pub async fn get_recent_vaults(&self) -> Result<Vec<String>, CommandError> {
        // 兼容早期版本写入的扩展长度路径：读取时统一还原，界面不再出现 `\\?\` 前缀。
        let guard = self.inner.settings.lock().await;
        Ok(guard
            .vault
            .recent_vaults
            .iter()
            .map(paths::simplified)
            .collect())
    }

    /// 记录一次打开的 Vault：去重后移到最前并限制数量。
    pub async fn record_recent_vault(&self, path: &str) -> Result<(), CommandError> {
        let mut settings = self.inner.settings.lock().await;
        let list = &mut settings.vault.recent_vaults;
        // 历史记录可能存过 verbatim 写法；写入时整体自清洁，避免同一目录出现两条。
        for item in list.iter_mut() {
            *item = paths::simplified(&*item);
        }
        let path = paths::simplified(path);
        list.retain(|item| *item != path);
        list.insert(0, path);
        list.truncate(MAX_RECENT_VAULTS);
        self.persist_settings(&settings)
    }

    /// 读取视频转笔记设置，缺失字段已在解析时取默认值。
    pub async fn get_video_settings(&self) -> VideoSettings {
        self.inner.settings.lock().await.video.clone()
    }

    /// 保存视频转笔记设置；写入前不改变其他小节。
    pub async fn set_video_settings(&self, settings: &VideoSettings) -> Result<(), CommandError> {
        settings.validate()?;
        let mut current = self.inner.settings.lock().await;
        let mut next = current.clone();
        next.video = settings.clone();
        self.persist_settings(&next)?;
        *current = next;
        Ok(())
    }

    /// 把设置内存镜像写透到 settings.toml。
    fn persist_settings(&self, settings: &SettingsFile) -> Result<(), CommandError> {
        envelope::save_toml(&self.inner.config_dir.join(FILE_NAME), settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::testutil;

    #[tokio::test]
    /// 非法视频设置不能覆盖此前已保存的配置，重开后仍保持原值。
    async fn rejects_invalid_video_settings_without_mutation() {
        let (storage, config, _vault) = testutil::test_storage().await;
        let original = storage.get_video_settings().await;
        let mut changed = original.clone();
        changed.note_folder = "../outside".into();
        assert!(storage.set_video_settings(&changed).await.is_err());
        assert_eq!(storage.get_video_settings().await, original);
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(reopened.get_video_settings().await, original);
    }

    #[tokio::test]
    /// 新存储应通过默认播种获得舒适字号。
    async fn defaults_to_comfortable_font_size() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        assert_eq!(storage.get_font_size().await, "comfortable");
    }

    #[tokio::test]
    /// 永久删除开关默认关闭：新存储必须落在回收站模式。
    async fn defaults_to_trash_delete() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        assert!(!storage.get_permanent_delete().await);
    }

    #[tokio::test]
    /// 永久删除开关写透后重开仍保持，且不影响其他小节。
    async fn persists_permanent_delete_across_reopen() {
        let (storage, config, _vault) = testutil::test_storage().await;
        storage.set_font_size("large").await.unwrap();
        storage.set_permanent_delete(true).await.unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert!(reopened.get_permanent_delete().await);
        assert_eq!(reopened.get_font_size().await, "large");
    }

    #[tokio::test]
    /// 四种合法字号均应可写入并重新读取。
    async fn persists_all_supported_font_sizes() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        for value in SUPPORTED_FONT_SIZES {
            storage.set_font_size(value).await.unwrap();
            assert_eq!(storage.get_font_size().await, value);
        }
    }

    #[tokio::test]
    /// 非法字号应被拒绝且不改变已保存的值。
    async fn rejects_invalid_font_size() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        storage.set_font_size("comfortable").await.unwrap();
        let error = storage.set_font_size("oversized").await.unwrap_err();
        assert_eq!(error.code, "VALIDATION_ERROR");
        assert_eq!(storage.get_font_size().await, "comfortable");
    }

    #[tokio::test]
    /// 最近 Vault 去重、置前并限制在 10 条以内。
    async fn records_recent_vaults_with_dedup() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        for index in 0..12 {
            storage
                .record_recent_vault(&format!("C:\\vault-{index}"))
                .await
                .unwrap();
        }
        storage.record_recent_vault("C:\\vault-11").await.unwrap();
        let list = storage.get_recent_vaults().await.unwrap();
        assert_eq!(list.len(), 10);
        assert_eq!(list[0], "C:\\vault-11");
        // 循环写入 12 个后截断保留 vault-11..vault-2，置前的 vault-11 之外首位是 vault-10。
        assert_eq!(list[1], "C:\\vault-10");
        assert!(!list.contains(&"C:\\vault-0".to_string()));
    }

    #[tokio::test]
    /// 打字练习偏好默认每词五遍、每页三个单词。
    async fn defaults_to_five_repeats_and_three_words() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        assert_eq!(
            storage.get_practice_settings().await,
            PracticeSettings::default()
        );
    }

    #[tokio::test]
    /// 练习偏好写透后重开仍保持，且不影响其他小节。
    async fn persists_practice_settings_across_reopen() {
        let (storage, config, _vault) = testutil::test_storage().await;
        storage.set_font_size("large").await.unwrap();
        storage
            .set_practice_settings(&PracticeSettings {
                repeats_per_word: 8,
                words_per_page: 2,
            })
            .await
            .unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(reopened.get_practice_settings().await.repeats_per_word, 8);
        assert_eq!(reopened.get_font_size().await, "large");
    }

    #[tokio::test]
    /// 非法练习参数被拒绝，且不覆盖已保存的值。
    async fn rejects_invalid_practice_settings_without_mutation() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        let error = storage
            .set_practice_settings(&PracticeSettings {
                repeats_per_word: 0,
                words_per_page: 3,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_ERROR");
        let error = storage
            .set_practice_settings(&PracticeSettings {
                repeats_per_word: 5,
                words_per_page: 99,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_ERROR");
        assert_eq!(
            storage.get_practice_settings().await,
            PracticeSettings::default()
        );
    }

    #[tokio::test]
    /// 被手改成越界值的配置在读取时钳制，不阻断练习入口。
    async fn clamps_out_of_range_practice_settings_on_read() {
        let (_storage, config, _vault) = testutil::test_storage().await;
        let file = SettingsFile {
            practice: PracticeSettings {
                repeats_per_word: 99,
                words_per_page: 0,
            },
            ..SettingsFile::default()
        };
        envelope::save_toml(&config.path().join(FILE_NAME), &file).unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(
            reopened.get_practice_settings().await,
            PracticeSettings {
                repeats_per_word: PracticeSettings::MAX_REPEATS,
                words_per_page: PracticeSettings::MIN_WORDS,
            }
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    /// verbatim 写法与普通写法指向同一目录：入库后只保留一条且不再带前缀。
    async fn normalizes_verbatim_recent_vaults() {
        let (storage, _config, _vault) = testutil::test_storage().await;
        storage.record_recent_vault(r"\\?\C:\vault").await.unwrap();
        storage.record_recent_vault(r"C:\vault").await.unwrap();
        assert_eq!(
            storage.get_recent_vaults().await.unwrap(),
            vec![r"C:\vault".to_string()]
        );
    }

    #[tokio::test]
    /// 语音模拟面试设置持久化且拒绝非法引擎值。
    async fn persists_and_validates_voice_settings() {
        let (storage, config, _vault) = testutil::test_storage().await;
        assert_eq!(storage.get_voice_settings().await, VoiceSettings::default());

        let invalid = VoiceSettings {
            asr_engine: "unknown".into(),
            ..VoiceSettings::default()
        };
        assert_eq!(
            storage.set_voice_settings(&invalid).await.unwrap_err().code,
            "VALIDATION_ERROR"
        );

        let custom = VoiceSettings {
            asr_engine: "local_whisper".into(),
            asr_provider_id: Some("deepseek".into()),
            auto_submit_after_voice: true,
            tts_enabled: true,
        };
        storage.set_voice_settings(&custom).await.unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(reopened.get_voice_settings().await, custom);
    }

    #[tokio::test]
    /// MCP 设置持久化且拒绝特权端口。
    async fn persists_and_validates_mcp_settings() {
        let (storage, config, _vault) = testutil::test_storage().await;
        assert_eq!(storage.get_mcp_settings().await, McpSettings::default());

        let invalid = McpSettings {
            port: 80,
            ..McpSettings::default()
        };
        assert_eq!(
            storage.set_mcp_settings(&invalid).await.unwrap_err().code,
            "VALIDATION_ERROR"
        );

        let custom = McpSettings {
            auto_start: false,
            port: 28123,
            require_auth: false,
        };
        storage.set_mcp_settings(&custom).await.unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(reopened.get_mcp_settings().await, custom);
    }

    #[tokio::test]
    /// 编辑器行宽与字体档位持久化且拒绝非法值。
    async fn persists_and_validates_editor_typography() {
        let (storage, config, _vault) = testutil::test_storage().await;
        assert_eq!(storage.get_editor_line_width().await, "comfortable");
        assert_eq!(storage.get_editor_font_family().await, "serif");

        assert_eq!(
            storage
                .set_editor_line_width("ultra")
                .await
                .unwrap_err()
                .code,
            "VALIDATION_ERROR"
        );
        assert_eq!(
            storage
                .set_editor_font_family("comic")
                .await
                .unwrap_err()
                .code,
            "VALIDATION_ERROR"
        );

        storage.set_editor_line_width("wide").await.unwrap();
        storage.set_editor_font_family("sans").await.unwrap();
        let reopened = Storage::open(config.path()).unwrap();
        assert_eq!(reopened.get_editor_line_width().await, "wide");
        assert_eq!(reopened.get_editor_font_family().await, "sans");
    }
}
