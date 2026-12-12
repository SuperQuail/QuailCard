//! 独立学习请求只借用当前供应商，永不登记到聊天任务树。
use crate::{
    agent_models::AgentChange,
    agent_study::{self, StudyDraft},
    error::CommandError,
};
use tauri::{AppHandle, Window};

/// 只向当前模型提交选区。
#[tauri::command]
pub async fn agent_translate_selection(
    app: AppHandle,
    provider_id: String,
    text: String,
) -> Result<String, CommandError> {
    agent_study::translate(&app, &provider_id, &text).await
}

/// 可选请求身份允许在模型返回前取消。
#[tauri::command]
pub async fn agent_prepare_study_note(
    app: AppHandle,
    window: Window,
    session_id: String,
    provider_id: String,
    selected_paths: Vec<String>,
    request_id: Option<String>,
    tz_offset_minutes: Option<i32>,
) -> Result<StudyDraft, CommandError> {
    agent_study::prepare(
        &app,
        window.label(),
        &session_id,
        &provider_id,
        selected_paths,
        request_id,
        tz_offset_minutes.unwrap_or_default(),
    )
    .await
}

/// 前端完成编辑器保存握手后才能提交草稿。
#[tauri::command]
pub async fn agent_save_study_note(
    app: AppHandle,
    window: Window,
    id: String,
) -> Result<AgentChange, CommandError> {
    agent_study::save(&app, window.label(), &id)
}

/// 取消只释放当前窗口的请求或草稿。
#[tauri::command]
pub fn agent_cancel_study_note(window: Window, id: String) -> Result<(), CommandError> {
    agent_study::cancel(window.label(), &id)
}
