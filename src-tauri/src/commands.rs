use std::path::PathBuf;

use tauri::State;
use zeroize::Zeroize;

use crate::{
    dictionary,
    error::CommandError,
    models::{
        AppPlatform, BootstrapData, ConnectionTestResult, DataFolderTarget, DataLocations,
        NoteFile, NoteSummary, OpenAiLoginMode, OpenAiLoginStart, OpenAiLoginStatus,
        PracticeSettings, ProviderInput, ProviderSummary, RenameOutcome, ReviewLimits,
        SaveNoteInput, StudyStats, VaultStatus,
    },
    paths,
    services::{
        card_deck as card_deck_service, link_update, word_group as word_group_service, AppServices,
        SpeechService,
    },
    storage::Storage,
    vaultfs::{documents::DocumentKind, effective_permanent, remover_for, VaultState},
};

// ============================================================
// Vault 与笔记文件
// ============================================================

/// 选择 Vault 根目录，加载卡片文件、重建索引并按配置自动启动或热切换本机 MCP 服务。
#[tauri::command]
pub async fn open_vault(
    app: tauri::AppHandle,
    agent_tasks: State<'_, crate::services::agent_tasks::AgentTasks>,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    mcp: State<'_, crate::mcp::McpServerHandle>,
    path: String,
) -> Result<String, CommandError> {
    if AppPlatform::current().is_android() {
        // Android 只有一个应用专属 Vault，禁止前端传入任意目录。
        return Err(CommandError::new(
            "VAULT_ANDROID_STORAGE_ONLY",
            "Android 仅使用应用专属 Vault 目录",
        ));
    }
    activate_vault(
        &app,
        agent_tasks.inner(),
        vault.inner(),
        storage.inner(),
        mcp.inner(),
        PathBuf::from(path),
        true,
    )
    .await
}

/// 打开/切换 Vault 的公共激活流程：加载笔记、卡片并热切换本机 MCP。
///
/// open_vault 与 Android 导入/默认库命令复用同一顺序，避免状态刷新出现分叉。
pub(crate) async fn activate_vault(
    app: &tauri::AppHandle,
    agent_tasks: &crate::services::agent_tasks::AgentTasks,
    vault: &VaultState,
    storage: &Storage,
    mcp: &crate::mcp::McpServerHandle,
    path: PathBuf,
    record_recent: bool,
) -> Result<String, CommandError> {
    agent_tasks.ensure_idle()?;
    let root = vault.set_root(path)?;
    let files = vault.scan()?;
    storage.open_vault(&root, &files).await?;
    // 对外只暴露简化后的路径：canonicalize 产生的 `\\?\` 前缀不应进入设置或界面。
    let display = paths::simplified(&root);
    if record_recent {
        storage.record_recent_vault(&display).await?;
    }
    let mcp_settings = storage.get_mcp_settings().await;
    let mcp_status = mcp.on_vault_opened(&mcp_settings).await;
    crate::mcp_bridge::emit_status(app, &mcp_status);
    Ok(display)
}

/// 关闭当前 Vault 的公共停用流程：停 MCP、清空内存索引与卡片缓存。
pub(crate) async fn deactivate_vault(
    app: &tauri::AppHandle,
    agent_tasks: &crate::services::agent_tasks::AgentTasks,
    vault: &VaultState,
    storage: &Storage,
    mcp: &crate::mcp::McpServerHandle,
) -> Result<(), CommandError> {
    agent_tasks.ensure_idle()?;
    mcp.stop().await;
    vault.clear_root()?;
    storage.close_vault().await?;
    let mcp_settings = storage.get_mcp_settings().await;
    let mcp_status = mcp.status(&mcp_settings).await;
    crate::mcp_bridge::emit_status(app, &mcp_status);
    Ok(())
}

/// 离开当前 Vault：停止本机 MCP 服务并清空内存索引与卡片缓存。
#[tauri::command]
pub async fn close_vault(
    app: tauri::AppHandle,
    agent_tasks: State<'_, crate::services::agent_tasks::AgentTasks>,
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    mcp: State<'_, crate::mcp::McpServerHandle>,
) -> Result<(), CommandError> {
    deactivate_vault(
        &app,
        agent_tasks.inner(),
        vault.inner(),
        storage.inner(),
        mcp.inner(),
    )
    .await
}

/// 查询历史打开的 Vault 路径。
#[tauri::command]
pub async fn get_recent_vaults(storage: State<'_, Storage>) -> Result<Vec<String>, CommandError> {
    storage.get_recent_vaults().await
}

/// 返回当前 Vault 根目录路径。
#[tauri::command]
pub async fn get_vault_path(vault: State<'_, VaultState>) -> Result<Option<String>, CommandError> {
    Ok(vault.root()?.map(paths::simplified))
}

/// 重新扫描 Vault 并整体刷新缓存，用于窗口聚焦时检测外部修改。
#[tauri::command]
pub async fn rescan_vault(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
) -> Result<usize, CommandError> {
    let files = vault.scan()?;
    let count = files.len();
    let root = vault
        .root()?
        .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先选择 Vault 文件夹"))?;
    storage.rescan_vault(&root, &files).await?;
    Ok(count)
}

/// 读取笔记文件并同步其索引缓存，返回新修改时间。
#[tauri::command]
pub async fn sync_note_index(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    path: String,
) -> Result<i64, CommandError> {
    let (content, mtime) = vault.read_note(&path)?;
    storage.upsert_note_index(&path, &content, mtime).await?;
    Ok(mtime)
}

/// 查询全部笔记摘要。
#[tauri::command]
pub async fn list_notes(storage: State<'_, Storage>) -> Result<Vec<NoteSummary>, CommandError> {
    storage.list_notes().await
}

/// 读取笔记文件内容与修改时间；标题按文档类型去掉 .md/.qword 扩展名。
#[tauri::command]
pub async fn read_note(
    vault: State<'_, VaultState>,
    path: String,
) -> Result<NoteFile, CommandError> {
    let (content, mtime) = vault.read_note(&path)?;
    let title = crate::vaultfs::documents::title_from_path(&path);
    Ok(NoteFile {
        path,
        title,
        content,
        mtime,
    })
}

/// 保存笔记文件并同步索引。
///
/// 单词组是 JSON 文档：先校验再落盘，并物化听写卡；非法内容不写盘。
#[tauri::command]
pub async fn write_note(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    input: SaveNoteInput,
) -> Result<i64, CommandError> {
    if DocumentKind::of_path(&input.path) == Some(DocumentKind::WordGroup) {
        return word_group_service::save(
            vault.inner(),
            storage.inner(),
            &input.path,
            &input.content,
        )
        .await;
    }
    if DocumentKind::of_path(&input.path) == Some(DocumentKind::CardDeck) {
        return card_deck_service::save(
            vault.inner(),
            storage.inner(),
            &input.path,
            &input.content,
        )
        .await;
    }
    let mtime = vault.write_note(&input.path, &input.content)?;
    storage
        .upsert_note_index(&input.path, &input.content, mtime)
        .await?;
    Ok(mtime)
}

/// 新建空白笔记文件并返回其内容。
#[tauri::command]
pub async fn create_note_file(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    folder: String,
    title: String,
) -> Result<NoteFile, CommandError> {
    let path = vault.create_note(&folder, &title)?;
    let (content, mtime) = vault.read_note(&path)?;
    storage.upsert_note_index(&path, &content, mtime).await?;
    Ok(NoteFile {
        path: path.clone(),
        title,
        content,
        mtime,
    })
}

/// 新建文件夹。
#[tauri::command]
pub async fn create_folder(vault: State<'_, VaultState>, path: String) -> Result<(), CommandError> {
    vault.create_folder(&path)
}

/// 重命名笔记文件并同步索引、卡片路径与其他笔记里的双链。
#[tauri::command]
pub async fn rename_note_file(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    old_path: String,
    new_path: String,
) -> Result<RenameOutcome, CommandError> {
    rename_and_rewrite_links(vault.inner(), storage.inner(), &old_path, &new_path, false).await
}

/// 删除笔记文件。
///
/// `permanent` 由前端按设置显式传入：false 走系统回收站，并把卡片移入
/// 隔离区，使用户从回收站还原笔记后卡片与复习历史能一并回来；true 直接
/// 永久删除笔记与卡片。
#[tauri::command]
pub async fn delete_note_file(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    path: String,
    permanent: bool,
) -> Result<(), CommandError> {
    // Android 没有系统回收站，设置与调用参数都不能关闭永久删除。
    let permanent = effective_permanent(permanent, AppPlatform::current().is_android());
    // 先删文件再改存储：文件删除失败时卡片状态保持原样，不会出现
    // "笔记还在但卡片已被拆走"的不一致。
    vault.delete_note(&path, remover_for(permanent))?;
    if permanent {
        storage.delete_note_paths(&path).await?;
    } else {
        storage.detach_note_paths(&path).await?;
    }
    Ok(())
}

/// 重命名文件夹并同步其下索引、卡片路径与其他笔记里的双链。
#[tauri::command]
pub async fn rename_folder(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    old_path: String,
    new_path: String,
) -> Result<RenameOutcome, CommandError> {
    rename_and_rewrite_links(vault.inner(), storage.inner(), &old_path, &new_path, true).await
}

/// 改名 + 联动改写引用链接的共用流程。
///
/// 顺序是先规划后改名：改名之后索引里没有旧路径，`[[旧名]]` 指向谁将无从判断。
/// 改名本身失败直接返回错误；链接改写失败只记入 failed_notes，不回滚文件名。
async fn rename_and_rewrite_links(
    vault: &VaultState,
    storage: &Storage,
    old_path: &str,
    new_path: &str,
    folder: bool,
) -> Result<RenameOutcome, CommandError> {
    let pending = if storage.get_update_links_on_rename().await {
        Some(link_update::plan(storage, old_path).await)
    } else {
        None
    };
    let renamed = if folder {
        vault.rename_folder(old_path, new_path)?
    } else {
        vault.rename_note(old_path, new_path)?
    };
    storage.rename_note_paths(old_path, &renamed).await?;
    let report = match pending {
        Some(pending) => link_update::apply(vault, storage, pending, old_path, &renamed).await?,
        None => link_update::RewriteReport::default(),
    };
    Ok(report.into_outcome(renamed))
}

/// 删除文件夹及其全部内容。
///
/// 与单篇删除同构：回收站模式下只把卡片移入隔离区，永久删除模式下连同
/// 卡片一并清除。
#[tauri::command]
pub async fn delete_folder(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    path: String,
    permanent: bool,
) -> Result<(), CommandError> {
    // 与单篇删除共用同一生效值，Android 上文件与卡片都必须走永久删除分支。
    let permanent = effective_permanent(permanent, AppPlatform::current().is_android());
    vault.delete_folder(&path, remover_for(permanent))?;
    if permanent {
        storage.delete_folder_paths(&path).await?;
    } else {
        storage.detach_folder_paths(&path).await?;
    }
    Ok(())
}

// ============================================================
// 供应商、保险库与系统
// ============================================================

/// 返回应用启动所需的笔记、供应商和活动配置。
#[tauri::command]
pub async fn get_bootstrap_data(
    storage: State<'_, Storage>,
    vault: State<'_, VaultState>,
) -> Result<BootstrapData, CommandError> {
    let platform = AppPlatform::current();
    let is_android = platform.is_android();
    Ok(BootstrapData {
        notes: storage.list_notes().await?,
        providers: storage.list_providers().await?,
        active_provider_id: storage.get_active_provider_id().await?,
        study_stats: storage.get_study_stats().await?,
        font_size: storage.get_font_size().await,
        editor_line_width: storage.get_editor_line_width().await,
        editor_font_family: storage.get_editor_font_family().await,
        vault_path: vault.root()?.map(paths::simplified),
        recent_vaults: storage.get_recent_vaults().await?,
        ai_grading_enabled: storage.get_ai_grading_enabled().await?,
        vocab_review_mode: storage.get_vocab_review_mode().await,
        permanent_delete: effective_permanent(storage.get_permanent_delete().await, is_android),
        update_links_on_rename: storage.get_update_links_on_rename().await,
        practice_settings: storage.get_practice_settings().await,
        review_limits: storage.get_review_limits().await,
        voice_settings: storage.get_voice_settings().await,
        mcp_settings: storage.get_mcp_settings().await,
        platform,
    })
}

/// 设置并持久化界面字号档位并返回当前档位。
#[tauri::command]
pub async fn set_font_size(
    storage: State<'_, Storage>,
    font_size: String,
) -> Result<String, CommandError> {
    storage.set_font_size(&font_size).await?;
    Ok(font_size)
}

/// 设置并持久化编辑器行宽档位（comfortable / wide）。
#[tauri::command]
pub async fn set_editor_line_width(
    storage: State<'_, Storage>,
    width: String,
) -> Result<String, CommandError> {
    storage.set_editor_line_width(&width).await?;
    Ok(width)
}

/// 设置并持久化编辑器正文字体档位（serif / sans）。
#[tauri::command]
pub async fn set_editor_font_family(
    storage: State<'_, Storage>,
    family: String,
) -> Result<String, CommandError> {
    storage.set_editor_font_family(&family).await?;
    Ok(family)
}

/// 设置"删除笔记时跳过回收站直接永久删除"。
#[tauri::command]
pub async fn set_permanent_delete(
    storage: State<'_, Storage>,
    enabled: bool,
) -> Result<bool, CommandError> {
    let effective = effective_permanent(enabled, AppPlatform::current().is_android());
    storage.set_permanent_delete(effective).await?;
    Ok(effective)
}

/// 设置"改名时更新引用链接"。
#[tauri::command]
pub async fn set_update_links_on_rename(
    storage: State<'_, Storage>,
    enabled: bool,
) -> Result<bool, CommandError> {
    storage.set_update_links_on_rename(enabled).await?;
    Ok(enabled)
}

/// 设置"使用问答时启用AI评分"。
#[tauri::command]
pub async fn set_ai_grading_enabled(
    storage: State<'_, Storage>,
    enabled: bool,
) -> Result<bool, CommandError> {
    storage.set_ai_grading_enabled(enabled).await?;
    Ok(enabled)
}

/// 设置单词卡默认复习模式（dictation / recognition）。
#[tauri::command]
pub async fn set_vocab_review_mode(
    storage: State<'_, Storage>,
    mode: String,
) -> Result<String, CommandError> {
    storage.set_vocab_review_mode(&mode).await?;
    Ok(mode)
}

/// 保存打字背诵偏好并回显后端实际生效的值。
#[tauri::command]
pub async fn set_practice_settings(
    storage: State<'_, Storage>,
    input: PracticeSettings,
) -> Result<PracticeSettings, CommandError> {
    storage.set_practice_settings(&input).await?;
    Ok(storage.get_practice_settings().await)
}

/// 保存每日复习上限偏好并回显后端实际生效的值。
#[tauri::command]
pub async fn set_review_limits(
    storage: State<'_, Storage>,
    input: ReviewLimits,
) -> Result<ReviewLimits, CommandError> {
    storage.set_review_limits(&input).await?;
    Ok(storage.get_review_limits().await)
}

/// 查询学习统计。
#[tauri::command]
pub async fn get_study_stats(storage: State<'_, Storage>) -> Result<StudyStats, CommandError> {
    storage.get_study_stats().await
}

/// 设置当前活动供应商。
#[tauri::command]
pub async fn set_active_provider(
    storage: State<'_, Storage>,
    provider_id: String,
) -> Result<(), CommandError> {
    storage.set_active_provider(&provider_id).await
}

/// 删除供应商及其加密凭据。
#[tauri::command]
pub async fn delete_provider(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    provider_id: String,
) -> Result<(), CommandError> {
    services.delete_provider(&storage, &provider_id).await
}

/// 创建或更新供应商非敏感配置。
#[tauri::command]
pub async fn save_provider(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: ProviderInput,
) -> Result<ProviderSummary, CommandError> {
    services.save_provider(&storage, input).await
}

/// 使用当前表单中的供应商配置发起真实连接测试。
#[tauri::command]
pub async fn test_provider(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    input: ProviderInput,
) -> Result<ConnectionTestResult, CommandError> {
    services.test_provider(&storage, input).await
}

/// 启动 OpenAI 浏览器 PKCE 或设备码登录。
#[tauri::command]
pub async fn start_openai_login(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    provider_id: String,
    mode: OpenAiLoginMode,
) -> Result<OpenAiLoginStart, CommandError> {
    // Android 暂不支持 OpenAI 登录，前端置灰之外后端也必须拒绝绕过调用。
    if AppPlatform::current().is_android() {
        return Err(CommandError::new(
            "OPENAI_LOGIN_UNSUPPORTED",
            "Android 暂不支持 OpenAI 登录",
        ));
    }
    services
        .start_openai_login(&storage, &provider_id, mode)
        .await
}

/// 查询 OpenAI OAuth 后台登录进度。
#[tauri::command]
pub async fn get_openai_login_status(
    services: State<'_, AppServices>,
    attempt_id: String,
) -> Result<OpenAiLoginStatus, CommandError> {
    services.get_openai_login_status(&attempt_id).await
}

/// 取消仍在等待用户授权的 OpenAI OAuth 登录。
#[tauri::command]
pub async fn cancel_openai_login(
    services: State<'_, AppServices>,
    attempt_id: String,
) -> Result<OpenAiLoginStatus, CommandError> {
    services.cancel_openai_login(&attempt_id).await
}

/// 注销 OpenAI OAuth 并清理加密保险库凭据。
#[tauri::command]
pub async fn logout_openai(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    provider_id: String,
) -> Result<ProviderSummary, CommandError> {
    services.logout_openai(&storage, &provider_id).await
}

/// 查询加密凭据保险库的保护模式和锁定状态。
#[tauri::command]
pub async fn get_vault_status(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
) -> Result<VaultStatus, CommandError> {
    services.get_vault_status(&storage).await
}

/// 使用临时密码参数解锁保险库并立即清零参数内存。
#[tauri::command]
pub async fn unlock_vault(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    mut password: String,
) -> Result<VaultStatus, CommandError> {
    let result = services.unlock_vault(&storage, &password).await;
    password.zeroize();
    result
}

/// 设置或更换保险库密码并立即清零参数内存。
#[tauri::command]
pub async fn set_vault_password(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
    mut password: String,
) -> Result<VaultStatus, CommandError> {
    let result = services.set_vault_password(&storage, &password).await;
    password.zeroize();
    result
}

/// 移除用户密码并恢复默认加密保护。
#[tauri::command]
pub async fn remove_vault_password(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
) -> Result<VaultStatus, CommandError> {
    services.remove_vault_password(&storage).await
}

/// 手动清除当前会话中的密码派生密钥。
#[tauri::command]
pub async fn lock_vault(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
) -> Result<VaultStatus, CommandError> {
    services.lock_vault(&storage).await
}

/// 忘记密码时丢弃全部凭据并恢复默认保护。
#[tauri::command]
pub async fn reset_vault(
    storage: State<'_, Storage>,
    services: State<'_, AppServices>,
) -> Result<VaultStatus, CommandError> {
    services.reset_vault(&storage).await
}

/// 查询内置 ECDICT 词典中的单词条目。
#[tauri::command]
pub async fn lookup_dictionary_word(
    dictionary: State<'_, dictionary::Dictionary>,
    word: String,
) -> Result<Option<dictionary::DictionaryEntry>, CommandError> {
    dictionary.lookup(&word).await
}

/// 合成单词发音并返回可播放的音频 Data URL。
#[tauri::command]
pub async fn synthesize_speech(
    speech: State<'_, SpeechService>,
    text: String,
) -> Result<String, CommandError> {
    speech.synthesize(&text).await
}

/// 查询卡片数据与应用配置目录的位置信息。
#[tauri::command]
pub async fn get_data_locations(
    storage: State<'_, Storage>,
) -> Result<DataLocations, CommandError> {
    Ok(DataLocations {
        cards_dir: storage.cards_dir().map(paths::simplified),
        config_dir: storage.config_dir().to_string_lossy().to_string(),
    })
}

/// 在系统文件管理器中打开数据目录。
///
/// 前端只提交目标枚举，路径由服务端从存储状态解析后经 opener 打开，
/// 不接受任何前端路径，杜绝目录注入。
#[tauri::command]
pub async fn reveal_data_folder(
    app: tauri::AppHandle,
    storage: State<'_, Storage>,
    target: DataFolderTarget,
) -> Result<(), CommandError> {
    use tauri_plugin_opener::OpenerExt;
    let directory = match target {
        DataFolderTarget::Cards => storage.cards_dir().ok_or_else(|| {
            CommandError::new("VAULT_NOT_OPEN", "打开 Vault 后才能查看卡片数据目录")
        })?,
        DataFolderTarget::Config => storage.config_dir().to_path_buf(),
    };
    // 首次保存前目录可能尚不存在，打开前确保可见。
    std::fs::create_dir_all(&directory)?;
    app.opener()
        .open_path(directory.as_os_str().to_string_lossy(), None::<&str>)
        .map_err(|error| {
            eprintln!("OPEN_FOLDER_ERROR(detail): {error}");
            CommandError::new("OPEN_FOLDER_ERROR", "无法打开文件夹，请稍后重试")
        })
}

/// 校验外部链接：仅放行无控制字符的 http / https / mailto 地址，阻断 file:// 与脚本协议。
pub(crate) fn validate_external_url(raw: &str) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return Err(CommandError::validation("链接地址无效或过长"));
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|_| CommandError::validation("链接地址格式无效"))?;
    match parsed.scheme() {
        "http" | "https" => {
            if parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
            {
                return Err(CommandError::validation("仅支持无凭据的标准网页链接"));
            }
            Ok(parsed.into())
        }
        "mailto" => Ok(parsed.into()),
        _ => Err(CommandError::validation(
            "仅支持打开 http、https 或 mailto 链接",
        )),
    }
}

/// 在系统默认浏览器或邮件客户端中安全打开经白名单校验的外部链接。
#[tauri::command]
pub async fn open_external_url(app: tauri::AppHandle, url: String) -> Result<(), CommandError> {
    use tauri_plugin_opener::OpenerExt;
    let validated = validate_external_url(&url)?;
    app.opener()
        .open_url(&validated, None::<&str>)
        .map_err(|error| {
            eprintln!("OPEN_URL_ERROR(detail): {error}");
            CommandError::new("OPEN_URL_ERROR", "无法打开外部链接，请稍后重试")
        })
}

#[cfg(test)]
mod external_url_tests {
    use super::validate_external_url;

    #[test]
    /// 外部链接校验仅放行标准 http/https/mailto，拒绝文件、脚本与带凭据 URL。
    fn validates_external_url_schemes() {
        assert!(validate_external_url("https://example.com/docs?q=1#top").is_ok());
        assert!(validate_external_url("http://localhost:8080/api").is_ok());
        assert!(validate_external_url("mailto:test@example.com").is_ok());

        for blocked in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "data:text/html,hi",
            "https://user:pass@example.com",
            "https://example.com/\nline",
        ] {
            assert!(
                validate_external_url(blocked).is_err(),
                "不应放行危险链接：{blocked}"
            );
        }
    }
}
