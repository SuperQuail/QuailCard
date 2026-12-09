//! 本机 MCP Server 生命周期与对外控制句柄。
//!
//! 职责：管理 127.0.0.1 监听任务、响应 Vault 打开/切换/关闭自动启停或热切换、
//! 生成客户端接入配置片段（仅后端受控写入剪贴板，Token 不外泄至前端 DTO）。

pub(crate) mod auth;
mod generation;
mod http;
pub(crate) mod ports;
mod protocol;
mod resources;
mod tools;
mod tools_learning;
mod tools_vault;

use std::{path::Path, sync::Arc};

use serde_json::json;
use tokio::{
    net::TcpListener,
    sync::{Mutex, Notify},
    task::JoinHandle,
};
use zeroize::Zeroizing;

use self::{auth::McpTokenStore, ports::McpHost, protocol::McpProtocol};
use crate::{
    error::CommandError,
    models::{McpClientConfigTarget, McpSettings, McpStatus},
    paths,
};

/// 正在运行的本机 HTTP 监听任务状态。
struct RunningServer {
    port: u16,
    require_auth: bool,
    shutdown: Arc<Notify>,
    task: JoinHandle<()>,
}

/// 本机 MCP Server 的可变运行态，统一由异步互斥锁串行化启停与切换。
struct ServerState {
    running: Option<RunningServer>,
    last_error: Option<String>,
    require_auth: bool,
}

/// 挂在 Tauri App State 上的本机 MCP 管理器，负责全生命周期编排。
pub struct McpServerHandle {
    tokens: Arc<McpTokenStore>,
    protocol: Arc<McpProtocol>,
    host: Arc<dyn McpHost>,
    state: Mutex<ServerState>,
}

impl McpServerHandle {
    /// 初始化本机 MCP 管理器（不立即监听端口，待打开 Vault 或手动启动时绑定）。
    pub(crate) fn new(config_dir: &Path, host: Arc<dyn McpHost>) -> Result<Self, CommandError> {
        let tokens = Arc::new(McpTokenStore::open(config_dir)?);
        let protocol = Arc::new(McpProtocol::new(host.clone()));
        Ok(Self {
            tokens,
            protocol,
            host,
            state: Mutex::new(ServerState {
                running: None,
                last_error: None,
                require_auth: McpSettings::default().require_auth,
            }),
        })
    }

    /// 打开或切换 Vault 后调用：清空旧库拆卡会话，并按设置自动启动或保持运行（原地热切换）。
    ///
    /// 契约：端口冲突等启动失败只记录状态并返回快照，绝不阻断用户打开 Vault。
    pub(crate) async fn on_vault_opened(&self, settings: &McpSettings) -> McpStatus {
        self.protocol.reset_vault_state().await;
        if !settings.auto_start {
            return self.status(settings).await;
        }
        let mut guard = self.state.lock().await;
        guard.require_auth = settings.require_auth;
        if let Some(current) = &guard.running {
            if current.port == settings.port && current.require_auth == settings.require_auth {
                guard.last_error = None;
                return self.snapshot_locked(&guard);
            }
        }
        self.restart_locked(&mut guard, settings).await;
        self.snapshot_locked(&guard)
    }

    /// 离开 Vault 或应用退出时调用：清空拆卡会话并停止本机端口监听。
    pub(crate) async fn stop(&self) {
        self.protocol.reset_vault_state().await;
        let mut guard = self.state.lock().await;
        stop_running(&mut guard).await;
        guard.last_error = None;
    }

    /// 手动启动或按最新配置重启 MCP 服务（设置保存后也走此入口）。
    pub(crate) async fn start_or_restart(
        &self,
        settings: &McpSettings,
    ) -> Result<McpStatus, CommandError> {
        if !settings.is_valid() {
            return Err(CommandError::validation(
                "MCP 端口必须在 1024 到 65535 之间",
            ));
        }
        let mut guard = self.state.lock().await;
        guard.require_auth = settings.require_auth;
        self.restart_locked(&mut guard, settings).await;
        if let Some(error) = guard.last_error.clone() {
            return Err(CommandError::new("MCP_START_FAILED", error));
        }
        Ok(self.snapshot_locked(&guard))
    }

    /// 应用配置变更：若服务当前正在运行且端口或鉴权开关有变，自动平滑重启。
    pub(crate) async fn apply_settings(&self, settings: &McpSettings) -> McpStatus {
        let mut guard = self.state.lock().await;
        guard.require_auth = settings.require_auth;
        let needs_restart = guard.running.as_ref().is_some_and(|run| {
            run.port != settings.port || run.require_auth != settings.require_auth
        });
        if needs_restart {
            self.restart_locked(&mut guard, settings).await;
        }
        self.snapshot_locked(&guard)
    }

    /// 返回当前安全状态快照（不含任何 Token 明文）。
    pub(crate) async fn status(&self, settings: &McpSettings) -> McpStatus {
        let mut guard = self.state.lock().await;
        guard.require_auth = settings.require_auth;
        self.snapshot_locked(&guard)
    }

    /// 轮换本机 Bearer Token，旧 Token 立即失效。
    pub(crate) fn regenerate_token(&self) -> Result<(), CommandError> {
        self.tokens.regenerate()
    }

    /// 在后端组装客户端配置文本（仅用于受控写入剪贴板，不返回给前端 DTO）。
    pub(crate) async fn build_client_config_text(
        &self,
        settings: &McpSettings,
        target: McpClientConfigTarget,
    ) -> Result<Zeroizing<String>, CommandError> {
        let port = {
            let guard = self.state.lock().await;
            guard
                .running
                .as_ref()
                .map(|run| run.port)
                .unwrap_or(settings.port)
        };
        let endpoint = format!("http://127.0.0.1:{port}/mcp");
        let text = match target {
            McpClientConfigTarget::EndpointOnly => endpoint,
            McpClientConfigTarget::Generic => {
                let mut server = serde_json::Map::new();
                server.insert("type".into(), json!("http"));
                server.insert("url".into(), json!(endpoint));
                if settings.require_auth {
                    let token = self.tokens.current()?;
                    server.insert(
                        "headers".into(),
                        json!({ "Authorization": format!("Bearer {}", token.as_str()) }),
                    );
                }
                let root = json!({ "mcpServers": { "quailcard": server } });
                serde_json::to_string_pretty(&root).unwrap_or_else(|_| root.to_string())
            }
            McpClientConfigTarget::ClaudeCode => {
                if settings.require_auth {
                    let token = self.tokens.current()?;
                    format!(
                        "claude mcp add --transport http quailcard {endpoint} --header \"Authorization: Bearer {}\"",
                        token.as_str()
                    )
                } else {
                    format!("claude mcp add --transport http quailcard {endpoint}")
                }
            }
        };
        Ok(Zeroizing::new(text))
    }

    /// 停掉旧监听后尝试绑定新端口，失败写入安全错误并保持已停止态。
    async fn restart_locked(&self, guard: &mut ServerState, settings: &McpSettings) {
        stop_running(guard).await;
        let bind_addr = format!("127.0.0.1:{}", settings.port);
        match TcpListener::bind(&bind_addr).await {
            Ok(listener) => {
                let bound_port = listener
                    .local_addr()
                    .map(|addr| addr.port())
                    .unwrap_or(settings.port);
                let shutdown = Arc::new(Notify::new());
                let task = tokio::spawn(http::serve_loop(
                    listener,
                    bound_port,
                    settings.require_auth,
                    self.tokens.clone(),
                    self.protocol.clone(),
                    shutdown.clone(),
                ));
                guard.running = Some(RunningServer {
                    port: bound_port,
                    require_auth: settings.require_auth,
                    shutdown,
                    task,
                });
                guard.last_error = None;
            }
            Err(error) => {
                eprintln!("MCP_BIND_ERROR(detail): {error} addr={bind_addr}");
                guard.last_error = Some(format!(
                    "无法监听本机端口 {}，可能已被其他程序占用，请在设置中更换端口后重试",
                    settings.port
                ));
            }
        }
    }

    /// 从当前锁内状态构造对外安全快照。
    fn snapshot_locked(&self, guard: &ServerState) -> McpStatus {
        let bound_vault = self.host.vault_root().ok().flatten().map(paths::simplified);
        match &guard.running {
            Some(run) => McpStatus {
                running: true,
                endpoint: Some(format!("http://127.0.0.1:{}/mcp", run.port)),
                bound_vault,
                auth_enabled: run.require_auth,
                error: None,
            },
            None => McpStatus {
                running: false,
                endpoint: None,
                bound_vault,
                auth_enabled: guard.require_auth,
                error: guard.last_error.clone(),
            },
        }
    }
}

/// 停止现有监听循环并等待后台任务退出。
async fn stop_running(guard: &mut ServerState) {
    if let Some(current) = guard.running.take() {
        current.shutdown.notify_waiters();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), current.task).await;
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
