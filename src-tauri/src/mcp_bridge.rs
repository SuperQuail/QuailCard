//! MCP 应用组合根：将 Tauri 管理的 Vault、Storage、词典、视频与事件总线桥接到 `McpHost`。

use std::path::PathBuf;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{Emitter, Manager};
use zeroize::Zeroizing;

use crate::{
    agent_bridge,
    agent_cards::CardsAdapter,
    agent_learning,
    agent_models::{AgentChange, AgentMemory},
    agent_video::VideoAdapter,
    agent_word_groups::WordGroupsAdapter,
    dictionary::Dictionary,
    error::CommandError,
    mcp::ports::{McpFuture, McpHost},
    models::{
        AdoptCardsInput, AdoptCardsResult, Backlink, CardInput, McpStatus, NoteCard, NoteSummary,
        ReviewCard, ReviewQueueFilter, StudyDashboard, StudyStats,
    },
    services::{
        agent_ports::{
            AgentCards, AgentRepository, AgentVideo, AgentWordGroups, PreparedGeneration,
        },
        generation_dictionary::resolve_lookup_result,
    },
    storage::Storage,
    vaultfs::{documents::DocumentKind, VaultState},
};

/// 前端订阅的 Vault 外部变更事件名。
pub(crate) const EVENT_VAULT_CHANGED: &str = "mcp://vault-changed";
/// 前端订阅的 MCP 运行态变更事件名。
pub(crate) const EVENT_STATUS_CHANGED: &str = "mcp://status-changed";

/// MCP 变更广播载荷（不含正文或敏感凭据）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpVaultChangedPayload {
    kind: &'static str,
    path: Option<String>,
}

/// 广播 MCP 运行态变化给前端状态栏与设置页。
pub(crate) fn emit_status(app: &tauri::AppHandle, status: &McpStatus) {
    let _ = app.emit(EVENT_STATUS_CHANGED, status);
}

/// 广播 Vault 数据变化给前端，以无打扰方式刷新文件树、卡片或提示未保存草稿冲突。
pub(crate) fn emit_vault_changed(app: &tauri::AppHandle, kind: &'static str, path: Option<String>) {
    let _ = app.emit(EVENT_VAULT_CHANGED, McpVaultChangedPayload { kind, path });
}

/// 将受控文本写入系统剪贴板（用于一键复制客户端配置，不让 Token 经过前端 DTO）。
#[cfg(not(target_os = "android"))]
pub(crate) async fn copy_text_to_clipboard(text: Zeroizing<String>) -> Result<(), CommandError> {
    tokio::task::spawn_blocking(move || {
        let mut clipboard = arboard::Clipboard::new().map_err(|error| {
            eprintln!("MCP_CLIPBOARD_OPEN_ERROR(detail): {error}");
            CommandError::new("CLIPBOARD_ERROR", "无法访问系统剪贴板，请稍后重试")
        })?;
        clipboard.set_text(text.as_str()).map_err(|error| {
            eprintln!("MCP_CLIPBOARD_WRITE_ERROR(detail): {error}");
            CommandError::new("CLIPBOARD_ERROR", "写入系统剪贴板失败，请稍后重试")
        })
    })
    .await
    .map_err(|_| CommandError::new("CLIPBOARD_ERROR", "复制配置任务异常中断"))?
}

/// Android 暂未接入文本剪贴板：返回安全错误码，保持复制配置命令可降级。
#[cfg(target_os = "android")]
pub(crate) async fn copy_text_to_clipboard(_text: Zeroizing<String>) -> Result<(), CommandError> {
    Err(CommandError::new(
        "CLIPBOARD_ERROR",
        "Android 暂不支持复制文本到系统剪贴板",
    ))
}

/// 依托 Tauri AppHandle 实现的 `McpHost` 组合根。
pub(crate) struct TauriMcpHost {
    app: tauri::AppHandle,
}

impl TauriMcpHost {
    /// 创建绑定当前桌面应用实例的 MCP 宿主适配器。
    pub(crate) fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

impl McpHost for TauriMcpHost {
    /// 读取当前 Vault 根目录。
    fn vault_root(&self) -> Result<Option<PathBuf>, CommandError> {
        self.app.state::<VaultState>().root()
    }

    /// 复用 Agent 仓库搜索全库文档。
    fn search_notes(&self, query: &str) -> Result<Value, CommandError> {
        agent_bridge::files(&self.app)?.search(query, &[])
    }

    /// 复用 Agent 仓库读取受控文档原文与 SHA-256 哈希。
    fn read_note(&self, path: &str) -> Result<Value, CommandError> {
        agent_bridge::files(&self.app)?.read(path)
    }

    /// 读取最大 4 MiB 文档原文供范围读取、大纲与结构化分页使用。
    fn read_note_full(&self, path: &str) -> Result<Value, CommandError> {
        agent_bridge::files(&self.app)?.read_large(path)
    }

    /// 轻量校验受控文档存在并返回规范化路径。
    fn document_exists(&self, path: &str) -> Result<String, CommandError> {
        agent_bridge::files(&self.app)?.exists(path)
    }

    /// 直接读取内存笔记索引，避免全库扫盘。
    fn list_notes<'a>(&'a self) -> McpFuture<'a, Vec<NoteSummary>> {
        Box::pin(async move { self.app.state::<Storage>().list_notes().await })
    }

    /// 查询指向指定笔记的全部反链。
    fn get_backlinks<'a>(&'a self, path: &'a str) -> McpFuture<'a, Vec<Backlink>> {
        Box::pin(async move { self.app.state::<Storage>().backlinks(path).await })
    }

    /// 查询指定文档下某张卡片的完整详情。
    fn get_card<'a>(
        &'a self,
        note_path: &'a str,
        card_id: &'a str,
    ) -> McpFuture<'a, Option<NoteCard>> {
        Box::pin(async move {
            let cards = self
                .app
                .state::<Storage>()
                .list_note_cards(note_path)
                .await?;
            Ok(cards.into_iter().find(|card| card.id == card_id))
        })
    }

    /// 写盘、记录可撤销 change、按文档类型同步索引/卡片并通知前端刷新。
    fn apply_note_change<'a>(
        &'a self,
        operation_id: &'a str,
        path: &'a str,
        content: &'a str,
        expected_hash: Option<&'a str>,
    ) -> McpFuture<'a, AgentChange> {
        Box::pin(async move {
            let files = agent_bridge::files(&self.app)?;
            let change = files.change(operation_id, path, content, expected_hash)?;
            match DocumentKind::of_path(&change.path) {
                Some(DocumentKind::WordGroup) | Some(DocumentKind::CardDeck) => {
                    let adapter = WordGroupsAdapter {
                        app: self.app.clone(),
                    };
                    adapter.sync(&change.path, content).await?;
                }
                _ => {
                    let vault = self.app.state::<VaultState>();
                    let target = vault.agent_document_path(&change.path)?;
                    let mtime = std::fs::metadata(&target)
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|duration| duration.as_secs() as i64)
                        .unwrap_or_default();
                    self.app
                        .state::<Storage>()
                        .upsert_note_index(&change.path, content, mtime)
                        .await?;
                }
            }
            emit_vault_changed(&self.app, "note", Some(change.path.clone()));
            Ok(change)
        })
    }

    /// 读取已有结构化文档（.qword / .qdeck）原文。
    fn load_structured_doc<'a>(&'a self, path: &'a str) -> McpFuture<'a, Option<String>> {
        Box::pin(async move {
            let adapter = WordGroupsAdapter {
                app: self.app.clone(),
            };
            adapter.load(path).await
        })
    }

    /// 查询随应用打包的只读 ECDICT 词典。
    fn lookup_dictionary<'a>(&'a self, args: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let dictionary = self.app.state::<Dictionary>();
            let content = resolve_lookup_result(&*dictionary, args).await.content;
            let parsed = serde_json::from_str::<Value>(&content).unwrap_or_else(|_| {
                json!({"ok": false, "error": {"code": "DICTIONARY_ERROR", "message": "词典结果解析失败"}})
            });
            if parsed["ok"].as_bool() != Some(true) {
                let code = match parsed["error"]["code"].as_str() {
                    Some("INVALID_SCHEMA") => "INVALID_SCHEMA",
                    _ => "DICTIONARY_ERROR",
                };
                let message = parsed["error"]["message"]
                    .as_str()
                    .unwrap_or("词典查询失败")
                    .to_string();
                return Err(CommandError::new(code, message));
            }
            Ok(parsed)
        })
    }

    /// MCP 宿主拥有当前库的读取范围，文档与卡片归属仍由存储检查。
    fn card_tool<'a>(&'a self, name: &'a str, args: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            CardsAdapter {
                app: self.app.clone(),
            }
            .manage(name, args, &[])
            .await
        })
    }

    /// 为 Markdown 笔记直接保存单张卡片并广播刷新事件。
    fn save_card<'a>(
        &'a self,
        input: CardInput,
        expected_revision: Option<u64>,
    ) -> McpFuture<'a, NoteCard> {
        Box::pin(async move {
            let card = self
                .app
                .state::<Storage>()
                .save_card_with_revision(input, expected_revision)
                .await?;
            emit_vault_changed(&self.app, "card", Some(card.note_path.clone()));
            Ok(card)
        })
    }

    /// 准备固定材料快照的 5 步拆卡会话（不依赖内置模型供应商）。
    fn prepare_generation<'a>(
        &'a self,
        path: &'a str,
        kind: &'a str,
    ) -> McpFuture<'a, PreparedGeneration> {
        Box::pin(
            async move { agent_learning::prepare_note_generation(&self.app, path, kind).await },
        )
    }

    /// 采纳已校验的拆卡草稿并广播刷新事件。
    fn adopt_generated_cards<'a>(
        &'a self,
        input: AdoptCardsInput,
    ) -> McpFuture<'a, AdoptCardsResult> {
        Box::pin(async move {
            let note_path = input.note_path.clone();
            let result = self.app.state::<Storage>().adopt_cards(&input).await?;
            emit_vault_changed(&self.app, "card", Some(note_path));
            Ok(result)
        })
    }

    /// 运行 B 站视频字幕转录（无需内置模型供应商）。
    fn video_transcript<'a>(&'a self, url: &'a str, options: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let adapter = VideoAdapter {
                app: self.app.clone(),
                provider_id: String::new(),
                owner: "mcp".to_string(),
                require_provider_vision: false,
            };
            adapter.run_options(url, false, options).await
        })
    }

    /// 运行 B 站视频结构化笔记整理（使用当前活动模型供应商），完成后同步索引并通知前端。
    fn video_note<'a>(&'a self, url: &'a str, options: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let provider_id = self.app.state::<Storage>().get_active_provider_id().await?;
            let adapter = VideoAdapter {
                app: self.app.clone(),
                provider_id,
                owner: "mcp".to_string(),
                require_provider_vision: false,
            };
            let summary = adapter.run_options(url, true, options).await?;
            if let Some(note_path) = summary.get("notePath").and_then(Value::as_str) {
                let vault = self.app.state::<VaultState>();
                if let Ok((content, mtime)) = vault.read_note(note_path) {
                    let _ = self
                        .app
                        .state::<Storage>()
                        .upsert_note_index(note_path, &content, mtime)
                        .await;
                }
                emit_vault_changed(&self.app, "note", Some(note_path.to_string()));
            }
            Ok(summary)
        })
    }

    /// 分页读取 MCP 归属视频任务的转录全文。
    fn video_transcript_read<'a>(
        &'a self,
        task_id: &'a str,
        offset: usize,
        limit: usize,
    ) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let adapter = VideoAdapter {
                app: self.app.clone(),
                provider_id: String::new(),
                owner: "mcp".to_string(),
                require_provider_vision: false,
            };
            adapter.read_transcript(task_id, offset, limit).await
        })
    }

    /// 抽取视频指定秒数画面（外部视觉客户端直接看图，不要求内置供应商支持视觉）。
    fn video_shot<'a>(&'a self, task_id: &'a str, at: f64) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let adapter = VideoAdapter {
                app: self.app.clone(),
                provider_id: String::new(),
                owner: "mcp".to_string(),
                require_provider_vision: false,
            };
            adapter.shot(task_id, at).await
        })
    }

    /// 只读查询组卷/到期复习队列。
    fn get_review_queue<'a>(&'a self, filter: ReviewQueueFilter) -> McpFuture<'a, Vec<ReviewCard>> {
        Box::pin(async move {
            self.app
                .state::<Storage>()
                .get_filtered_review_queue(filter)
                .await
        })
    }

    /// 只读查询学习看板统计与 12 周热力图。
    fn get_study_dashboard<'a>(&'a self, tz_offset_minutes: i32) -> McpFuture<'a, StudyDashboard> {
        Box::pin(async move {
            self.app
                .state::<Storage>()
                .get_study_dashboard(tz_offset_minutes)
                .await
        })
    }

    /// 查询学习统计摘要。
    fn get_study_stats<'a>(&'a self) -> McpFuture<'a, StudyStats> {
        Box::pin(async move { self.app.state::<Storage>().get_study_stats().await })
    }

    /// 查询当前 Vault 已索引文档总数。
    fn note_count<'a>(&'a self) -> McpFuture<'a, usize> {
        Box::pin(async move { Ok(self.app.state::<Storage>().list_notes().await?.len()) })
    }

    /// 查询某次写入改动记录与磁盘核对状态。
    fn get_change(&self, change_id: &str) -> Result<AgentChange, CommandError> {
        agent_bridge::files(&self.app)?.get_change(change_id)
    }

    /// 撤销指定改动记录、重扫索引并广播刷新事件。
    fn undo_change<'a>(&'a self, change_id: &'a str) -> McpFuture<'a, AgentChange> {
        Box::pin(async move {
            let change = agent_bridge::undo(&self.app, change_id).await?;
            emit_vault_changed(&self.app, "note", Some(change.path.clone()));
            Ok(change)
        })
    }

    /// 读取长期学习偏好。
    fn get_memory(&self) -> Result<AgentMemory, CommandError> {
        agent_bridge::files(&self.app)?.memory()
    }

    /// 保存长期学习偏好并广播变更事件。
    fn save_memory<'a>(&'a self, content: &'a str) -> McpFuture<'a, AgentMemory> {
        Box::pin(async move {
            let memory = agent_bridge::files(&self.app)?.save_memory(content)?;
            emit_vault_changed(&self.app, "memory", None);
            Ok(memory)
        })
    }
}
