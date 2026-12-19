mod agent_autonomy_bridge;
mod agent_autonomy_commands;
mod agent_autonomy_models;
mod agent_bridge;
mod agent_cards;
mod agent_child_executor;
mod agent_commands;
mod agent_execution_settings;
mod agent_learning;
mod agent_models;
mod agent_observation;
mod agent_progress_commands;
mod agent_public_history;
mod agent_study;
mod agent_study_commands;
mod agent_video;
mod agent_word_groups;
mod agent_writes;
mod ai;
mod android_vault;
#[cfg(test)]
mod architecture_tests;
mod attachment_commands;
mod card_commands;
mod card_deck;
mod card_deck_commands;
mod card_generation;
mod commands;
mod commands_links;
mod dictionary;
#[cfg(target_os = "android")]
mod dictionary_android;
mod dictionary_staging;
mod error;
mod generation_commands;
mod image_clipboard;
mod mcp;
mod mcp_bridge;
mod mcp_commands;
mod models;
mod paths;
mod scheduler;
mod services;
mod storage;
mod structured_update;
mod user_file_access;
mod vault;
mod vault_archive;
mod vault_archive_commands;
mod vault_crypto;
mod vaultfs;
mod video;
mod video_bridge;
mod video_commands;
mod video_history;
mod video_login_commands;
mod voice_commands;
mod word_group;
mod word_group_commands;

#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

use tauri::Manager;
#[cfg(not(target_os = "android"))]
use tauri::Runtime;
use vaultfs::VaultState;

/// 定位内置 ECDICT 词典文件：发布时读取打包资源，开发时回退到源码资源目录。
#[cfg(not(target_os = "android"))]
fn resolve_dictionary_path<R: Runtime>(
    app: &tauri::App<R>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let resource_path = app.path().resource_dir()?.join("ecdict.db");
    if resource_path.exists() {
        return Ok(resource_path);
    }
    let dev_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/ecdict.db");
    Ok(dev_path)
}

/** Android 根层返回键最后一步：前端已落盘草稿，这里结束 Activity；桌面没有调用入口。 */
#[tauri::command]
fn exit_app(app: tauri::AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// 创建并运行 QuailCard 的 Tauri 应用实例。
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init());
    // Android 的自定义插件在后台线程复制词典资产，避免占用主线程。
    #[cfg(target_os = "android")]
    let builder = builder.plugin(dictionary_android::plugin());
    // Android 音频由系统 MediaCodec 解码；桥接命令只在 Rust 侧调用，不暴露给前端。
    #[cfg(target_os = "android")]
    let builder = builder.plugin(video::media::android::plugin());
    builder
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data_dir)?;
            let storage = storage::Storage::open(&app_data_dir)?;
            let services = services::AppServices::new()?;
            tauri::async_runtime::block_on(services.initialize(&storage))?;
            #[cfg(not(target_os = "android"))]
            let dictionary = dictionary::Dictionary::connect(&resolve_dictionary_path(app)?)?;
            #[cfg(target_os = "android")]
            let dictionary = dictionary::Dictionary::for_android(app.handle(), &app_data_dir);
            let speech = services::SpeechService::new(app_data_dir.join("speech"));
            let mcp_server = mcp::McpServerHandle::new(
                &app_data_dir,
                std::sync::Arc::new(mcp_bridge::TauriMcpHost::new(app.handle().clone())),
            )?;
            app.manage(storage);
            app.manage(services);
            app.manage(dictionary.clone());
            app.manage(speech);
            app.manage(mcp_server);
            app.manage(VaultState::new());
            app.manage(vault_archive_commands::VaultImportSessions::default());
            app.manage(services::agent_tasks::AgentTasks::default());
            #[cfg(target_os = "android")]
            {
                let dictionary = dictionary;
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = dictionary.ensure_ready().await {
                        eprintln!("DICTIONARY_BACKGROUND_PREPARE_ERROR: {error}");
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agent_autonomy_commands::agent_children,
            agent_autonomy_commands::agent_child_session,
            agent_autonomy_commands::agent_interrupt_child,
            agent_autonomy_commands::agent_message_child,
            agent_commands::agent_observe_session,
            agent_commands::agent_tool_inspection,
            agent_commands::agent_pending_writes,
            agent_commands::agent_resolve_card_confirmation,
            agent_commands::agent_sessions,
            agent_commands::agent_create_session,
            agent_commands::agent_session,
            agent_commands::agent_delete_session,
            agent_commands::agent_delete_message,
            agent_commands::agent_branch_session,
            agent_commands::agent_send,
            agent_commands::agent_regenerate,
            agent_commands::agent_status,
            agent_commands::agent_cancel,
            agent_commands::agent_acknowledge_write,
            agent_commands::agent_change,
            agent_commands::agent_undo,
            agent_commands::agent_memory,
            agent_commands::agent_save_memory,
            agent_commands::agent_save_review,
            agent_commands::agent_adopt_cards,
            agent_commands::agent_dismiss_card_drafts,
            agent_commands::agent_compact_context,
            agent_progress_commands::agent_learning_state,
            agent_progress_commands::agent_save_learning_settings,
            agent_progress_commands::agent_update_learning_record,
            agent_progress_commands::agent_delete_learning_record,
            agent_progress_commands::agent_clear_learning_cache,
            agent_progress_commands::agent_record_learning_word,
            agent_study_commands::agent_translate_selection,
            agent_study_commands::agent_prepare_study_note,
            agent_study_commands::agent_save_study_note,
            agent_study_commands::agent_cancel_study_note,
            // Vault 图片附件
            attachment_commands::get_vault_config,
            attachment_commands::set_attachment_folder,
            attachment_commands::import_note_attachment,
            attachment_commands::pick_and_import_note_image,
            attachment_commands::read_note_attachment,
            attachment_commands::copy_note_attachment_image,
            attachment_commands::save_note_attachment_as,
            attachment_commands::reveal_note_attachment,
            // Android 专属 Vault 与归档
            vault_archive_commands::get_android_vault_state,
            vault_archive_commands::create_android_vault,
            vault_archive_commands::open_android_vault,
            vault_archive_commands::prepare_android_vault_import,
            vault_archive_commands::confirm_android_vault_import,
            vault_archive_commands::cancel_android_vault_import,
            vault_archive_commands::export_android_vault_zip,
            // Vault 与笔记
            commands::open_vault,
            commands::close_vault,
            commands::get_vault_path,
            commands::get_recent_vaults,
            commands::sync_note_index,
            commands::rescan_vault,
            commands::list_notes,
            commands::read_note,
            commands::write_note,
            commands::create_note_file,
            commands::create_folder,
            // 单词组与独立卡组
            word_group_commands::create_word_group,
            word_group_commands::import_word_list,
            word_group_commands::append_word_group_entry,
            card_deck_commands::create_card_deck,
            commands::rename_note_file,
            commands::delete_note_file,
            commands::rename_folder,
            commands::delete_folder,
            commands_links::get_backlinks,
            // 卡片与搜索
            card_commands::card_maintenance,
            card_commands::save_card,
            card_commands::delete_card,
            card_commands::list_note_cards,
            card_commands::adopt_cards,
            card_commands::search,
            // 复习
            card_commands::get_review_queue,
            card_commands::get_filtered_review_queue,
            card_commands::get_study_dashboard,
            card_commands::check_dictation,
            card_commands::submit_review,
            card_commands::undo_last_review,
            card_commands::override_last_review_rating,
            card_commands::evaluate_answer,
            // 语音模拟面试与追问
            voice_commands::transcribe_voice,
            voice_commands::synthesize_interview_speech,
            voice_commands::synthesize_text_speech,
            voice_commands::interview_follow_up,
            voice_commands::set_voice_settings,
            // 生成
            card_commands::generate_cards,
            generation_commands::start_generation,
            generation_commands::get_generation_status,
            generation_commands::cancel_generation,
            // 视频转笔记
            video_commands::video_probe,
            video_login_commands::video_login_start,
            video_login_commands::video_login_status,
            video_login_commands::video_login_cancel,
            video_login_commands::video_avatar,
            video_login_commands::video_logout,
            video_commands::video_task_start,
            video_commands::video_task_status,
            video_commands::video_task_cancel,
            video_commands::video_components,
            video_commands::video_models,
            video_commands::video_download_model,
            video_commands::video_model_cancel,
            video_commands::video_download_status,
            video_commands::video_history,
            video_commands::video_get_settings,
            video_commands::video_save_settings,
            // 供应商、保险库与系统
            commands::get_bootstrap_data,
            commands::set_font_size,
            commands::set_editor_line_width,
            commands::set_editor_font_family,
            commands::open_external_url,
            commands::get_study_stats,
            commands::set_ai_grading_enabled,
            commands::set_vocab_review_mode,
            commands::set_practice_settings,
            commands::set_review_limits,
            commands::set_permanent_delete,
            commands::set_update_links_on_rename,
            commands::set_active_provider,
            commands::save_provider,
            commands::delete_provider,
            commands::test_provider,
            commands::start_openai_login,
            commands::get_openai_login_status,
            commands::cancel_openai_login,
            commands::logout_openai,
            commands::get_vault_status,
            commands::unlock_vault,
            commands::set_vault_password,
            commands::remove_vault_password,
            commands::lock_vault,
            commands::reset_vault,
            commands::lookup_dictionary_word,
            commands::synthesize_speech,
            commands::get_data_locations,
            commands::reveal_data_folder,
            // 本机 MCP 服务
            mcp_commands::get_mcp_status,
            mcp_commands::set_mcp_settings,
            mcp_commands::start_mcp_server,
            mcp_commands::stop_mcp_server,
            mcp_commands::regenerate_mcp_token,
            mcp_commands::copy_mcp_client_config,
            exit_app,
        ])
        .build(tauri::generate_context!())
        .expect("QuailCard 启动失败")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let mcp = app_handle.state::<mcp::McpServerHandle>();
                tauri::async_runtime::block_on(mcp.stop());
            }
        });
}
