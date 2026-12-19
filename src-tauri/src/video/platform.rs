//! 视频功能的平台事实：截图、本地 Whisper 等桌面专属能力只在这里判定。

use crate::{error::CommandError, models::AppPlatform};

use super::models::VideoOutputMode;

/// 当前平台能否抽帧；Android 已禁用截图，即使旧客户端请求也必须忽略。
pub(crate) fn supports_screenshots(platform: AppPlatform) -> bool {
    !platform.is_android()
}

/// 当前平台能否执行本地 whisper-cli；Android 不打包桌面二进制。
pub(crate) fn supports_local_whisper(platform: AppPlatform) -> bool {
    !platform.is_android()
}

/// 计算本次任务最终是否允许截图：平台能力、模式与显式/默认选择取交集。
pub(crate) fn effective_screenshots(
    platform: AppPlatform,
    requested: Option<bool>,
    default_enabled: bool,
    note: bool,
    mode: VideoOutputMode,
) -> bool {
    supports_screenshots(platform)
        && note
        && mode == VideoOutputMode::Note
        && requested.unwrap_or(default_enabled)
}

/// 统一的后端拒截图错误：入口被 UI 绕过时仍返回稳定错误码。
pub(crate) fn screenshots_unavailable() -> CommandError {
    CommandError::new(
        "VIDEO_SCREENSHOTS_UNAVAILABLE",
        "当前平台暂不支持视频截图，已保留文字笔记能力",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// Android 无论请求、设置或模式如何都不允许截图。
    fn android_never_screenshots() {
        for requested in [None, Some(false), Some(true)] {
            for mode in [VideoOutputMode::Note, VideoOutputMode::Transcript] {
                assert!(!effective_screenshots(
                    AppPlatform::Android,
                    requested,
                    true,
                    true,
                    mode,
                ));
            }
        }
    }

    #[test]
    /// 桌面端仍受笔记模式、输出模式与显式请求约束。
    fn desktop_respects_existing_screenshot_semantics() {
        assert!(effective_screenshots(
            AppPlatform::Desktop,
            Some(true),
            false,
            true,
            VideoOutputMode::Note,
        ));
        assert!(effective_screenshots(
            AppPlatform::Desktop,
            None,
            true,
            true,
            VideoOutputMode::Note,
        ));
        assert!(!effective_screenshots(
            AppPlatform::Desktop,
            Some(true),
            true,
            false,
            VideoOutputMode::Note,
        ));
        assert!(!effective_screenshots(
            AppPlatform::Desktop,
            Some(true),
            true,
            true,
            VideoOutputMode::Transcript,
        ));
        assert!(!effective_screenshots(
            AppPlatform::Desktop,
            None,
            false,
            true,
            VideoOutputMode::Note,
        ));
    }

    #[test]
    /// 本地 Whisper 只在桌面可用，Android 的拒绝错误码保持稳定。
    fn local_whisper_is_desktop_only() {
        assert!(supports_local_whisper(AppPlatform::Desktop));
        assert!(!supports_local_whisper(AppPlatform::Android));
        assert_eq!(
            screenshots_unavailable().code,
            "VIDEO_SCREENSHOTS_UNAVAILABLE"
        );
    }
}
