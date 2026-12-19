//! 语音模拟面试命令壳：只做参数接收、资源目录注入与委派，不承载业务或网络逻辑。

use tauri::{Manager, State};

use crate::{
    error::CommandError,
    models::{
        InterviewFollowUpInput, InterviewFollowUpResult, InterviewTtsInput, TextTtsInput,
        TranscribeVoiceInput, TranscribeVoiceResult, VoiceSettings,
    },
    services::AppServices,
    storage::Storage,
};

/// 将前端录音片段转写为文本（按语音设置分派 DeepSeek 在线 ASR 或本地 Whisper）。
#[tauri::command]
pub async fn transcribe_voice(
    app: tauri::AppHandle,
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: TranscribeVoiceInput,
) -> Result<TranscribeVoiceResult, CommandError> {
    // Android 的 resource_dir 是 asset:// URI，且不打包桌面 whisper 二进制。
    // 不把它当文件系统路径传给组件解析器；用户显式配置的路径仍由服务层处理。
    let resource_dir = if cfg!(target_os = "android") {
        None
    } else {
        app.path().resource_dir().ok()
    };
    services
        .transcribe_voice(&storage, resource_dir.as_deref(), input)
        .await
}

/// 调用 DeepSeek TTS 合成面试题朗读音频并返回 Data URL。
#[tauri::command]
pub async fn synthesize_interview_speech(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: InterviewTtsInput,
) -> Result<String, CommandError> {
    services.synthesize_interview_speech(&storage, input).await
}

/// 调用 DeepSeek TTS 合成选中文本朗读音频并返回 Data URL。
#[tauri::command]
pub async fn synthesize_text_speech(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: TextTtsInput,
) -> Result<String, CommandError> {
    services
        .synthesize_deepseek_speech(&storage, &input.text)
        .await
}

/// 模拟面试官生成二层追问或点评追问作答（不改写卡片排期）。
#[tauri::command]
pub async fn interview_follow_up(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: InterviewFollowUpInput,
) -> Result<InterviewFollowUpResult, CommandError> {
    services.interview_follow_up(&storage, input).await
}

/// 保存语音模拟面试设置并回显生效值。
#[tauri::command]
pub async fn set_voice_settings(
    storage: State<'_, Storage>,
    input: VoiceSettings,
) -> Result<VoiceSettings, CommandError> {
    storage.set_voice_settings(&input).await?;
    Ok(storage.get_voice_settings().await)
}
