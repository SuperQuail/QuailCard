//! 学习记录命令复用固定根目录和切库复验，文件处理留在存储层。
use crate::{
    agent_observation::read,
    error::CommandError,
    storage::agent::progress::{LearningRecord, LearningState, LearningWord},
};
use tauri::AppHandle;

/// 展开后的引用路径由存储层再次校验。
#[tauri::command]
pub async fn agent_learning_state(
    app: AppHandle,
    selected_paths: Vec<String>,
) -> Result<LearningState, CommandError> {
    read(&app, move |files| files.learning_state(&selected_paths)).await
}
/// 设置仅影响当前知识库。
#[tauri::command]
pub async fn agent_save_learning_settings(
    app: AppHandle,
    enabled: bool,
    track_words: bool,
) -> Result<(), CommandError> {
    read(&app, move |files| {
        files.save_learning_settings(enabled, track_words)
    })
    .await
}
/// 后端从现有记录恢复只读字段。
#[tauri::command]
pub async fn agent_update_learning_record(
    app: AppHandle,
    record: LearningRecord,
) -> Result<(), CommandError> {
    read(&app, move |files| files.update_learning_record(record)).await
}
/// 不删除关联原始资料。
#[tauri::command]
pub async fn agent_delete_learning_record(app: AppHandle, id: String) -> Result<(), CommandError> {
    read(&app, move |files| files.delete_learning_record(&id)).await
}
/// 清空后按需重建。
#[tauri::command]
pub async fn agent_clear_learning_cache(app: AppHandle) -> Result<(), CommandError> {
    read(&app, |files| files.clear_learning_cache()).await
}
/// 查询和收录使用同一词条契约。
#[tauri::command]
pub async fn agent_record_learning_word(
    app: AppHandle,
    input: LearningWord,
) -> Result<(), CommandError> {
    read(&app, move |files| files.record_learning_word(input)).await
}
