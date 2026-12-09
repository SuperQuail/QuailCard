//! MCP 端到端集成测试：覆盖本机 Streamable HTTP、鉴权/Host/Origin 拦截、
//! 全部工具读写与拆卡流程、切库热切换与关闭拒访。

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use super::*;
use crate::{
    agent_models::{AgentChange, AgentMemory},
    ai::{validate_generation_input, GenerationSession},
    card_deck,
    card_generation::note_content_hash,
    error::CommandError,
    mcp::ports::{McpFuture, McpHost},
    models::{
        AdoptCardsInput, AdoptCardsResult, Backlink, CardInput, GenerationContext, GenerationInput,
        McpClientConfigTarget, McpSettings, NoteCard, NoteSummary, ReviewCard, ReviewQueueFilter,
        StudyDashboard, StudyStats,
    },
    services::agent_ports::{AgentRepository, PreparedGeneration},
    storage::{agent::AgentFiles, testutil::TempDir, Storage},
    vaultfs::{documents::DocumentKind, VaultState},
    word_group,
};

/// 离线测试宿主：组合真实 VaultState + Storage + AgentFiles，不依赖 Tauri 窗口。
struct TestMcpHost {
    vault: VaultState,
    storage: Storage,
}

impl TestMcpHost {
    /// 构造已打开临时 Vault 的测试宿主。
    async fn opened(config_dir: &Path, vault_dir: &Path) -> Self {
        let vault = VaultState::new();
        let root = vault.set_root(vault_dir.to_path_buf()).unwrap();
        let storage = Storage::open(config_dir).unwrap();
        storage
            .open_vault(&root, &vault.scan().unwrap())
            .await
            .unwrap();
        Self { vault, storage }
    }

    /// 切换绑定的 Vault 根目录。
    async fn switch_vault(&self, next_dir: &Path) {
        let root = self.vault.set_root(next_dir.to_path_buf()).unwrap();
        self.storage
            .open_vault(&root, &self.vault.scan().unwrap())
            .await
            .unwrap();
    }

    /// 关闭当前 Vault。
    async fn close_vault(&self) {
        self.vault.clear_root().unwrap();
        self.storage.close_vault().await.unwrap();
    }

    /// 捕获当前 Vault 对应的 AgentFiles。
    fn files(&self) -> Result<AgentFiles, CommandError> {
        let root = self
            .vault
            .root()?
            .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先打开知识库"))?;
        AgentFiles::new(&root)
    }
}

impl McpHost for TestMcpHost {
    fn vault_root(&self) -> Result<Option<PathBuf>, CommandError> {
        self.vault.root()
    }

    fn search_notes(&self, query: &str) -> Result<Value, CommandError> {
        self.files()?.search(query, &[])
    }

    fn read_note(&self, path: &str) -> Result<Value, CommandError> {
        self.files()?.read(path)
    }

    fn read_note_full(&self, path: &str) -> Result<Value, CommandError> {
        self.files()?.read_large(path)
    }

    fn document_exists(&self, path: &str) -> Result<String, CommandError> {
        self.files()?.exists(path)
    }

    fn list_notes<'a>(&'a self) -> McpFuture<'a, Vec<NoteSummary>> {
        Box::pin(async move { self.storage.list_notes().await })
    }

    fn get_backlinks<'a>(&'a self, path: &'a str) -> McpFuture<'a, Vec<Backlink>> {
        Box::pin(async move { self.storage.backlinks(path).await })
    }

    fn get_card<'a>(
        &'a self,
        note_path: &'a str,
        card_id: &'a str,
    ) -> McpFuture<'a, Option<NoteCard>> {
        Box::pin(async move {
            let cards = self.storage.list_note_cards(note_path).await?;
            Ok(cards.into_iter().find(|card| card.id == card_id))
        })
    }

    fn apply_note_change<'a>(
        &'a self,
        operation_id: &'a str,
        path: &'a str,
        content: &'a str,
        expected_hash: Option<&'a str>,
    ) -> McpFuture<'a, AgentChange> {
        Box::pin(async move {
            let change = self
                .files()?
                .change(operation_id, path, content, expected_hash)?;
            match DocumentKind::of_path(&change.path) {
                Some(DocumentKind::WordGroup) => {
                    let doc = word_group::parse(content)?;
                    self.storage
                        .upsert_note_index(&change.path, content, 1)
                        .await?;
                    self.storage.sync_word_group_cards(&change.path, &doc)?;
                }
                Some(DocumentKind::CardDeck) => {
                    let doc = card_deck::parse(content)?;
                    self.storage
                        .upsert_note_index(&change.path, content, 1)
                        .await?;
                    self.storage.sync_card_deck_cards(&change.path, &doc)?;
                }
                _ => {
                    self.storage
                        .upsert_note_index(&change.path, content, 1)
                        .await?;
                }
            }
            Ok(change)
        })
    }

    fn load_structured_doc<'a>(&'a self, path: &'a str) -> McpFuture<'a, Option<String>> {
        Box::pin(async move {
            let target = self.vault.agent_document_path(path)?;
            match std::fs::read_to_string(&target) {
                Ok(content) => Ok(Some(content)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
    }

    fn lookup_dictionary<'a>(&'a self, args: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let words = args["words"].as_array().cloned().unwrap_or_default();
            Ok(
                json!({ "ok": true, "entries": words.into_iter().map(|w| json!({"word": w, "found": true, "phonetic": "/test/", "translation": "测试"})).collect::<Vec<_>>() }),
            )
        })
    }

    fn list_cards<'a>(&'a self, note_path: &'a str) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let cards = self.storage.list_note_cards(note_path).await?;
            Ok(json!({
                "path": note_path,
                "total": cards.len(),
                "truncated": false,
                "items": cards.iter().map(|c| json!({"id": c.id, "kind": c.kind, "front": c.front, "back": c.back})).collect::<Vec<_>>(),
            }))
        })
    }

    fn delete_card<'a>(&'a self, note_path: &'a str, card_id: &'a str) -> McpFuture<'a, Value> {
        Box::pin(async move {
            let card = self
                .storage
                .list_note_cards(note_path)
                .await?
                .into_iter()
                .find(|c| c.id == card_id)
                .ok_or_else(|| CommandError::new("CARD_NOT_FOUND", "卡片不存在"))?;
            self.storage.delete_card(card_id).await?;
            Ok(json!({ "path": note_path, "id": card.id, "kind": card.kind, "front": card.front }))
        })
    }

    fn save_card<'a>(&'a self, input: CardInput) -> McpFuture<'a, NoteCard> {
        Box::pin(async move { self.storage.save_card(input).await })
    }

    fn prepare_generation<'a>(
        &'a self,
        path: &'a str,
        kind: &'a str,
    ) -> McpFuture<'a, PreparedGeneration> {
        Box::pin(async move {
            let note = self.files()?.read(path)?;
            let content = note["content"].as_str().unwrap_or("").replace("\r\n", "\n");
            let hash = note_content_hash(&content);
            let root = self
                .vault
                .root()?
                .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "未打开库"))?
                .to_string_lossy()
                .to_string();
            let mode = match kind {
                "qa" => "ai-review",
                "vocabulary" => "dictation",
                _ => return Err(CommandError::validation("不支持的卡片类型")),
            };
            let input = GenerationInput {
                type_id: kind.into(),
                study_mode_id: mode.into(),
                note_title: path.trim_end_matches(".md").into(),
                source_text: content,
                images: vec![],
                requested_count: -1,
                context: Some(GenerationContext {
                    vault_path: root.clone(),
                    note_path: path.into(),
                    note_hash: hash.clone(),
                    selection: None,
                }),
            };
            validate_generation_input(&input)?;
            let snapshot = self.storage.validate_generation_context(&input)?;
            let session =
                GenerationSession::prepared(&input, snapshot.note_content, &snapshot.cards);
            Ok(PreparedGeneration {
                path: path.into(),
                kind: kind.into(),
                expected_vault_path: root,
                expected_note_hash: hash,
                input,
                session,
            })
        })
    }

    fn adopt_generated_cards<'a>(
        &'a self,
        input: AdoptCardsInput,
    ) -> McpFuture<'a, AdoptCardsResult> {
        Box::pin(async move { self.storage.adopt_cards(&input).await })
    }

    fn video_transcript<'a>(&'a self, url: &'a str, _options: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            Ok(
                json!({ "taskId": "vid-1", "url": url, "state": "completed", "output": "transcript" }),
            )
        })
    }

    fn video_note<'a>(&'a self, url: &'a str, _options: &'a Value) -> McpFuture<'a, Value> {
        Box::pin(async move {
            Ok(
                json!({ "taskId": "vid-2", "url": url, "state": "completed", "output": "note", "notePath": "视频/demo.md" }),
            )
        })
    }

    fn video_transcript_read<'a>(
        &'a self,
        task_id: &'a str,
        offset: usize,
        limit: usize,
    ) -> McpFuture<'a, Value> {
        Box::pin(async move {
            Ok(
                json!({ "taskId": task_id, "offset": offset, "limit": limit, "text": "[00:00] hello", "nextOffset": null }),
            )
        })
    }

    fn video_shot<'a>(&'a self, task_id: &'a str, at: f64) -> McpFuture<'a, Value> {
        Box::pin(async move {
            Ok(json!({
                "taskId": task_id,
                "path": "attachments/frame.jpg",
                "at": at,
                "stamp": "00:12",
                "image": { "mimeType": "image/jpeg", "dataBase64": "AQID" }
            }))
        })
    }

    fn get_review_queue<'a>(&'a self, filter: ReviewQueueFilter) -> McpFuture<'a, Vec<ReviewCard>> {
        Box::pin(async move { self.storage.get_filtered_review_queue(filter).await })
    }

    fn get_study_dashboard<'a>(&'a self, tz_offset_minutes: i32) -> McpFuture<'a, StudyDashboard> {
        Box::pin(async move { self.storage.get_study_dashboard(tz_offset_minutes).await })
    }

    fn get_study_stats<'a>(&'a self) -> McpFuture<'a, StudyStats> {
        Box::pin(async move { self.storage.get_study_stats().await })
    }

    fn note_count<'a>(&'a self) -> McpFuture<'a, usize> {
        Box::pin(async move { Ok(self.storage.list_notes().await?.len()) })
    }

    fn get_change(&self, change_id: &str) -> Result<AgentChange, CommandError> {
        self.files()?.get_change(change_id)
    }

    fn undo_change<'a>(&'a self, change_id: &'a str) -> McpFuture<'a, AgentChange> {
        Box::pin(async move {
            let change = self.files()?.get_change(change_id)?;
            if change.before.is_none()
                && matches!(
                    DocumentKind::of_path(&change.path),
                    Some(DocumentKind::WordGroup | DocumentKind::CardDeck)
                )
            {
                self.storage.delete_note_paths(&change.path).await?;
            }
            let has_cards = !self.storage.list_note_cards(&change.path).await?.is_empty();
            let undone = self.files()?.undo(change_id, has_cards)?;
            let root = self.vault.root()?.unwrap();
            self.storage
                .rescan_vault(&root, &self.vault.scan()?)
                .await?;
            Ok(undone)
        })
    }

    fn get_memory(&self) -> Result<AgentMemory, CommandError> {
        self.files()?.memory()
    }

    fn save_memory<'a>(&'a self, content: &'a str) -> McpFuture<'a, AgentMemory> {
        Box::pin(async move { self.files()?.save_memory(content) })
    }
}

/// 发送一次原始本机 HTTP/1.1 请求并返回 `(状态码, 响应头文本, 正文字符串)`。
async fn send_raw_http(port: u16, raw: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8(buf).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, head.to_string(), body.to_string())
}

/// 向本机 MCP 端点发送 JSON-RPC POST 请求。
async fn post_rpc(port: u16, token: Option<&str>, payload: Value) -> (u16, Value) {
    let body = payload.to_string();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (status, _, resp) = send_raw_http(port, &raw).await;
    let parsed = if resp.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&resp).unwrap()
    };
    (status, parsed)
}

/// 辅助函数：通过真实 MCP HTTP 端点调用一个工具并返回解析后的 JSON 文本与原始 content。
async fn call_tool(
    port: u16,
    token: &str,
    name: &str,
    arguments: Value,
) -> (bool, Value, Vec<Value>) {
    let (status, rpc) = post_rpc(
        port,
        Some(token),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
    .await;
    assert_eq!(status, 200);
    let is_error = rpc["result"]["isError"].as_bool().unwrap();
    let content = rpc["result"]["content"].as_array().unwrap().clone();
    let text = content[0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    (is_error, parsed, content)
}

/// 挑选一个当前本机空闲端口供端到端 HTTP 测试使用。
async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

#[tokio::test]
/// 端到端验证：自动启动、鉴权与来源防护、26 个工具清单、笔记/卡组/单卡/5步拆卡/视频抽帧/撤销/记忆与切库关闭。
async fn end_to_end_mcp_server_lifecycle_and_tools() {
    let config = TempDir::new();
    let vault1 = TempDir::new();
    let vault2 = TempDir::new();
    let host = Arc::new(TestMcpHost::opened(config.path(), vault1.path()).await);
    let server = McpServerHandle::new(config.path(), host.clone()).unwrap();

    let port = free_port().await;
    let settings = McpSettings {
        auto_start: true,
        port,
        require_auth: true,
    };
    let status = server.on_vault_opened(&settings).await;
    assert!(status.running);
    assert_eq!(
        status.endpoint.as_deref(),
        Some(format!("http://127.0.0.1:{port}/mcp").as_str())
    );
    assert!(status.auth_enabled);
    assert!(status.bound_vault.is_some());

    let token = server.tokens.current().unwrap();

    // 1. 缺失 Token 应返回 401；恶意 Origin / Host 应返回 403。
    let (unauth_status, _) =
        post_rpc(port, None, json!({"jsonrpc":"2.0","id":1,"method":"ping"})).await;
    assert_eq!(unauth_status, 401);

    let evil_origin = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}",
        token.as_str()
    );
    let (origin_status, _, _) = send_raw_http(port, &evil_origin).await;
    assert_eq!(origin_status, 403);

    // 2. initialize + notifications/initialized + tools/list
    let (init_status, init_resp) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
    )
    .await;
    assert_eq!(init_status, 200);
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "quailcard");
    assert!(init_resp["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("expectedHash"));

    let (notif_status, _) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    assert_eq!(notif_status, 202);

    let (_, list_resp) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    )
    .await;
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 37);

    // 验证 resources/templates/list 与无效 Session ID 404 校验
    let (tpl_status, tpl_resp) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","id":21,"method":"resources/templates/list"}),
    )
    .await;
    assert_eq!(tpl_status, 200);
    assert!(tpl_resp["result"]["resourceTemplates"]
        .as_array()
        .unwrap()
        .is_empty());

    let bad_sid_body = json!({"jsonrpc":"2.0","id":22,"method":"ping"}).to_string();
    let bad_sid_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nMcp-Session-Id: unknown-sid\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{bad_sid_body}",
        token.as_str(),
        bad_sid_body.len()
    );
    let (bad_sid_status, _, _) = send_raw_http(port, &bad_sid_raw).await;
    assert_eq!(bad_sid_status, 404);

    // 3. 笔记创建、读取、乐观锁修改、路径穿越拦截、索引同步与撤销
    let (err, created, _) = call_tool(
        port,
        token.as_str(),
        "create_note",
        json!({"path": "Rust/所有权.md", "content": "# 所有权\n\n每个值在同一时刻只有一个所有者。\n"}),
    )
    .await;
    assert!(!err);
    let first_hash = created["afterHash"].as_str().unwrap().to_string();
    assert_eq!(host.storage.list_notes().await.unwrap().len(), 1);

    let (err, traversal, _) = call_tool(
        port,
        token.as_str(),
        "read_note",
        json!({"path": "../secret.md"}),
    )
    .await;
    assert!(err);
    assert_eq!(traversal["error"]["code"], "VALIDATION_ERROR");

    let (err, edited, _) = call_tool(
        port,
        token.as_str(),
        "edit_note",
        json!({
            "path": "Rust/所有权.md",
            "content": "# 所有权\n\n每个值在同一时刻只有一个所有者。\n离开作用域时自动释放。\n\n## 借用规则\n不可变借用与可变借用互斥。\n",
            "expectedHash": first_hash
        }),
    )
    .await;
    assert!(!err);
    let edit_change_id = edited["changeId"].as_str().unwrap().to_string();
    let edited_hash = edited["afterHash"].as_str().unwrap().to_string();

    // 3b. 范围读取（compact/endLine）、大纲、篇内搜索、局部 patch_note、分页 list_notes 与反链
    let (err, outline, _) = call_tool(
        port,
        token.as_str(),
        "get_note_outline",
        json!({"path": "Rust/所有权.md"}),
    )
    .await;
    assert!(!err);
    let headings = outline["headings"].as_array().unwrap();
    assert_eq!(headings.len(), 2);
    assert_eq!(headings[1]["text"], "借用规则");
    assert_eq!(headings[1]["startLine"], 6);

    let (err, ranged, _) = call_tool(
        port,
        token.as_str(),
        "read_note",
        json!({"path": "Rust/所有权.md", "offset": 6, "endLine": 7}),
    )
    .await;
    assert!(!err);
    assert!(ranged["content"]
        .as_str()
        .unwrap()
        .contains("6|## 借用规则"));
    assert_eq!(ranged["endLine"], 7);

    let (err, found_in_note, _) = call_tool(
        port,
        token.as_str(),
        "search_in_note",
        json!({"path": "Rust/所有权.md", "query": "借用互斥", "contextLines": 1}),
    )
    .await;
    assert!(!err);
    assert_eq!(found_in_note["totalMatches"], 1);
    assert_eq!(found_in_note["matches"][0]["line"], 7);

    let (err, patched, _) = call_tool(
        port,
        token.as_str(),
        "patch_note",
        json!({
            "path": "Rust/所有权.md",
            "expectedHash": edited_hash,
            "oldText": "不可变借用与可变借用互斥。",
            "newText": "同一作用域内不可变借用与可变借用互斥。"
        }),
    )
    .await;
    assert!(!err, "patch_note failed: {patched}");
    let patch_change_id = patched["changeId"].as_str().unwrap().to_string();
    let (err, _, _) = call_tool(
        port,
        token.as_str(),
        "undo_change",
        json!({"changeId": patch_change_id}),
    )
    .await;
    assert!(!err);

    // 验证另一篇笔记引用产生反链 + list_notes 分页列出
    let (err, _, _) = call_tool(
        port,
        token.as_str(),
        "create_note",
        json!({"path": "Rust/总览.md", "content": "详见 [[所有权]]。\n"}),
    )
    .await;
    assert!(!err);
    let (err, backlinks, _) = call_tool(
        port,
        token.as_str(),
        "get_backlinks",
        json!({"path": "Rust/所有权.md"}),
    )
    .await;
    assert!(!err);
    assert_eq!(backlinks["total"], 1);
    let (err, listed_notes, _) = call_tool(
        port,
        token.as_str(),
        "list_notes",
        json!({"folder": "Rust", "kind": "markdown", "limit": 10}),
    )
    .await;
    assert!(!err);
    assert_eq!(listed_notes["total"], 2);

    // 4. 单词组与独立卡组创建、结构化分页读取、增量追加及撤销新建 .qdeck
    let (err, wg, _) = call_tool(
        port,
        token.as_str(),
        "create_word_group",
        json!({"path": "英语/核心词.qword", "words": [{"word": "resilient", "phonetic": "/rɪˈzɪliənt/", "meaning": "有复原力的"}]}),
    )
    .await;
    assert!(!err);
    assert_eq!(wg["cards"], 1);
    let (err, wg_read, _) = call_tool(
        port,
        token.as_str(),
        "read_word_group",
        json!({"path": "英语/核心词.qword", "offset": 1, "limit": 10}),
    )
    .await;
    assert!(!err);
    assert_eq!(wg_read["total"], 1);
    let (err, wg_appended, _) = call_tool(
        port,
        token.as_str(),
        "append_word_group",
        json!({
            "path": "英语/核心词.qword",
            "expectedHash": wg_read["hash"],
            "words": [{"word": "concise", "phonetic": "/kənˈsaɪs/", "meaning": "简明的"}]
        }),
    )
    .await;
    assert!(!err, "append_word_group failed: {wg_appended}");
    assert_eq!(wg_appended["pages"], 2);

    let (err, deck, _) = call_tool(
        port,
        token.as_str(),
        "create_card_deck",
        json!({"path": "面试/并发.qdeck", "cards": [{"kind": "qa", "front": "什么是 CAS？", "back": "比较并交换原子操作", "rubric": ["无锁原子更新"]}]}),
    )
    .await;
    assert!(!err);
    assert_eq!(deck["cards"], 1);
    let (err, deck_read, _) = call_tool(
        port,
        token.as_str(),
        "read_card_deck",
        json!({"path": "面试/并发.qdeck"}),
    )
    .await;
    assert!(!err);
    assert_eq!(deck_read["total"], 1);
    let (err, deck_appended, _) = call_tool(
        port,
        token.as_str(),
        "append_card_deck",
        json!({
            "path": "面试/并发.qdeck",
            "expectedHash": deck_read["hash"],
            "cards": [{"kind": "cloze", "front": "HTTP/2 通过 {{c1::多路复用}} 解决队头阻塞"}]
        }),
    )
    .await;
    assert!(!err, "append_card_deck failed: {deck_appended}");
    assert_eq!(deck_appended["pages"], 2);

    // 验证新建 .qdeck 后立即撤销（此前因漏掉 CardDeck 会必然失败）
    let (err, temp_deck, _) = call_tool(
        port,
        token.as_str(),
        "create_card_deck",
        json!({"path": "面试/临时.qdeck", "cards": [{"kind": "cloze", "front": "{{c1::临时}}卡"}]}),
    )
    .await;
    assert!(!err);
    let (err, undo_deck, _) = call_tool(
        port,
        token.as_str(),
        "undo_change",
        json!({"changeId": temp_deck["changeId"]}),
    )
    .await;
    assert!(!err, "undo create_card_deck failed: {undo_deck}");
    assert_eq!(undo_deck["state"], "undone");

    // 5. 直接 save_card（含省略 back 的 cloze 卡）+ get_card + 5 步锚点拆卡（验证 MCP 工具名与数组 rubric）
    let (err, saved_cloze, _) = call_tool(
        port,
        token.as_str(),
        "save_card",
        json!({
            "notePath": "Rust/所有权.md",
            "kind": "cloze",
            "front": "Rust 每个值同时只有 {{c1::一个}} 所有者"
        }),
    )
    .await;
    assert!(!err, "save_card cloze without back failed: {saved_cloze}");
    let cloze_card_id = saved_cloze["id"].as_str().unwrap().to_string();
    let (err, full_card, _) = call_tool(
        port,
        token.as_str(),
        "get_card",
        json!({"path": "Rust/所有权.md", "cardId": cloze_card_id}),
    )
    .await;
    assert!(!err);
    assert_eq!(full_card["kind"], "cloze");
    let (err, _, _) = call_tool(
        port,
        token.as_str(),
        "delete_card",
        json!({"path": "Rust/所有权.md", "cardId": cloze_card_id}),
    )
    .await;
    assert!(!err);

    let (err, saved_card, _) = call_tool(
        port,
        token.as_str(),
        "save_card",
        json!({
            "notePath": "Rust/所有权.md",
            "kind": "qa",
            "front": "Rust 值离开作用域会发生什么？",
            "back": "自动释放对应资源"
        }),
    )
    .await;
    assert!(!err);
    let saved_card_id = saved_card["id"].as_str().unwrap().to_string();

    let (err, started, _) = call_tool(
        port,
        token.as_str(),
        "start_card_generation",
        json!({"path": "Rust/所有权.md", "kind": "qa"}),
    )
    .await;
    assert!(!err);
    let gen_id = started["generationId"].as_str().unwrap().to_string();
    let instruction = started["instruction"].as_str().unwrap();
    assert!(instruction.contains("finish_card_generation"));
    assert!(!instruction.contains("finish_generation"));

    let (err, mat, _) = call_tool(
        port,
        token.as_str(),
        "read_generation_material",
        json!({"generationId": gen_id}),
    )
    .await;
    assert!(!err);
    assert!(mat["totalLines"].as_u64().unwrap() >= 3);

    let (err, planned, _) = call_tool(
        port,
        token.as_str(),
        "plan_cards",
        json!({
            "generationId": gen_id,
            "items": [{
                "itemId": "own-1",
                "keyword": "唯一所有者",
                "sourceRange": {"startLine": 3, "endLine": 3},
                "imageRef": null
            }]
        }),
    )
    .await;
    assert!(!err);
    assert_eq!(planned["ok"], true);

    let (err, emitted, _) = call_tool(
        port,
        token.as_str(),
        "emit_card",
        json!({
            "generationId": gen_id,
            "schema_version": 1,
            "type_id": "qa",
            "itemId": "own-1",
            "fields": {
                "front": "Rust 中每个值在同一时刻可以有几个所有者？",
                "back": "只能有一个所有者。",
                "detail": "所有权基础规则",
                "rubric": ["唯一所有者"]
            }
        }),
    )
    .await;
    assert!(!err, "emit_card failed: {emitted}");
    assert_eq!(emitted["accepted"], true);

    let (err, finished, _) = call_tool(
        port,
        token.as_str(),
        "finish_card_generation",
        json!({"generationId": gen_id, "reason": "全部考点已落地", "adopt": true}),
    )
    .await;
    assert!(!err);
    assert_eq!(finished["adopted"], true);
    assert_eq!(finished["cards"].as_array().unwrap().len(), 1);

    // 6. list_cards / delete_card / get_review_queue / get_study_dashboard
    let (err, listed, _) = call_tool(
        port,
        token.as_str(),
        "list_cards",
        json!({"path": "Rust/所有权.md"}),
    )
    .await;
    assert!(!err);
    assert_eq!(listed["total"], 2);

    let (err, _, _) = call_tool(
        port,
        token.as_str(),
        "delete_card",
        json!({"path": "Rust/所有权.md", "cardId": saved_card_id}),
    )
    .await;
    assert!(!err);

    let (err, queue, _) = call_tool(
        port,
        token.as_str(),
        "get_review_queue",
        json!({"mode": "cram", "compact": true}),
    )
    .await;
    assert!(!err);
    assert_eq!(queue["total"], 5);

    let (err, dash, _) = call_tool(
        port,
        token.as_str(),
        "get_study_dashboard",
        json!({"includeHeatmap": false}),
    )
    .await;
    assert!(!err);
    assert_eq!(dash["totalCards"], 5);
    assert!(dash.get("heatmap").is_none());

    // 7. video_shot 返回 MCP 原生 image block，且文本块不含 Base64
    let (err, shot, shot_blocks) = call_tool(
        port,
        token.as_str(),
        "video_shot",
        json!({"taskId": "vid-1", "at": 12.5}),
    )
    .await;
    assert!(!err);
    assert!(shot.get("image").is_none());
    assert_eq!(shot_blocks.len(), 2);
    assert_eq!(shot_blocks[1]["type"], "image");
    assert_eq!(shot_blocks[1]["mimeType"], "image/jpeg");
    assert_eq!(shot_blocks[1]["data"], "AQID");

    // 8. 长期记忆 + Resources + Prompts + 撤销改动
    let (err, _, _) = call_tool(
        port,
        token.as_str(),
        "save_memory",
        json!({"content": "偏好中文简明问答卡"}),
    )
    .await;
    assert!(!err);
    let (err, mem_tool, _) = call_tool(port, token.as_str(), "get_memory", json!({})).await;
    assert!(!err);
    assert_eq!(mem_tool["content"], "偏好中文简明问答卡");

    let (_, res_resp) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","id":9,"method":"resources/read","params":{"uri":"quailcard://memory"}}),
    )
    .await;
    assert_eq!(
        res_resp["result"]["contents"][0]["text"],
        "偏好中文简明问答卡"
    );

    let (_, prompt_resp) = post_rpc(
        port,
        Some(token.as_str()),
        json!({"jsonrpc":"2.0","id":10,"method":"prompts/get","params":{"name":"quailcard_split_cards","arguments":{"path":"Rust/所有权.md","kind":"qa"}}}),
    )
    .await;
    assert!(prompt_resp["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("start_card_generation"));

    let (err, undone, _) = call_tool(
        port,
        token.as_str(),
        "undo_change",
        json!({"changeId": edit_change_id}),
    )
    .await;
    assert!(!err);
    assert_eq!(undone["state"], "undone");

    // 9. 客户端配置生成（确认包含 Bearer Token）
    let cfg = server
        .build_client_config_text(&settings, McpClientConfigTarget::Generic)
        .await
        .unwrap();
    assert!(cfg.contains(token.as_str()));
    assert!(cfg.contains(&format!("http://127.0.0.1:{port}/mcp")));

    // 10. 切库原地热切换：端口不变，但旧库内容不可见
    host.switch_vault(vault2.path()).await;
    let switched = server.on_vault_opened(&settings).await;
    assert!(switched.running);
    assert_eq!(switched.endpoint, status.endpoint);
    let (err, search_v2, _) =
        call_tool(port, token.as_str(), "search_notes", json!({"query": ""})).await;
    assert!(!err);
    assert!(search_v2["notes"].as_array().unwrap().is_empty());

    // 11. 离开 Vault 后服务停止，连接被拒绝
    host.close_vault().await;
    server.stop().await;
    assert!(!server.status(&settings).await.running);
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}
