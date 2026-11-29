//! 本机 MCP 服务的 Tauri 命令入口：只做参数接收、状态注入与委派。

use tauri::State;

use crate::{
    error::CommandError,
    mcp::McpServerHandle,
    mcp_bridge,
    models::{McpClientConfigTarget, McpSettings, McpStatus},
    storage::Storage,
};

/// 查询本机 MCP 服务当前运行态快照（不含 Token 明文）。
#[tauri::command]
pub async fn get_mcp_status(
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
) -> Result<McpStatus, CommandError> {
    let settings = storage.get_mcp_settings().await;
    Ok(mcp.status(&settings).await)
}

/// 保存本机 MCP 配置，并在服务运行中时自动按新端口/鉴权平滑重启。
#[tauri::command]
pub async fn set_mcp_settings(
    app: tauri::AppHandle,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
    input: McpSettings,
) -> Result<McpSettings, CommandError> {
    storage.set_mcp_settings(&input).await?;
    let effective = storage.get_mcp_settings().await;
    let status = mcp.apply_settings(&effective).await;
    mcp_bridge::emit_status(&app, &status);
    Ok(effective)
}

/// 手动启动或重启本机 MCP 服务。
#[tauri::command]
pub async fn start_mcp_server(
    app: tauri::AppHandle,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
) -> Result<McpStatus, CommandError> {
    let settings = storage.get_mcp_settings().await;
    let status = mcp.start_or_restart(&settings).await?;
    mcp_bridge::emit_status(&app, &status);
    Ok(status)
}

/// 手动停止本机 MCP 服务。
#[tauri::command]
pub async fn stop_mcp_server(
    app: tauri::AppHandle,
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
) -> Result<McpStatus, CommandError> {
    mcp.stop().await;
    let settings = storage.get_mcp_settings().await;
    let status = mcp.status(&settings).await;
    mcp_bridge::emit_status(&app, &status);
    Ok(status)
}

/// 轮换本机 MCP Bearer Token，旧 Token 立即失效。
#[tauri::command]
pub async fn regenerate_mcp_token(mcp: State<'_, McpServerHandle>) -> Result<(), CommandError> {
    mcp.regenerate_token()
}

/// 按目标格式在后端组装 MCP 客户端配置并直接写入系统剪贴板（不经过前端 DTO）。
#[tauri::command]
pub async fn copy_mcp_client_config(
    storage: State<'_, Storage>,
    mcp: State<'_, McpServerHandle>,
    target: McpClientConfigTarget,
) -> Result<(), CommandError> {
    let settings = storage.get_mcp_settings().await;
    let text = mcp.build_client_config_text(&settings, target).await?;
    mcp_bridge::copy_text_to_clipboard(text).await
}
