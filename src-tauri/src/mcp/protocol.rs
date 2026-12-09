//! MCP JSON-RPC 2.0 协议分发层（支持 Streamable HTTP 2025-03-26 规范）。
//!
//! 方法采用表驱动分发，维护有界客户端会话表与拆卡会话表，并统一映射安全错误码。

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc, time::Instant};

use serde_json::{json, Value};
use tokio::sync::Mutex;

use super::{
    generation::GenerationStore,
    ports::McpHost,
    resources,
    tools::{self, McpToolContext, McpToolEntry, ToolInvokeError},
};

/// 默认通告的 MCP 协议版本。
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
/// 兼容协商的 MCP 协议版本集合。
const SUPPORTED_PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// 同时保留的 MCP 会话上限，防止长期运行内存无限增长。
const MAX_SESSIONS: usize = 128;
/// MCP 客户端会话空闲过期时长（4 小时）。
const SESSION_TTL: std::time::Duration = std::time::Duration::from_secs(4 * 60 * 60);

/// HTTP 层收到的协议处理结果。
pub(crate) enum HttpOutcome {
    /// 返回标准 JSON-RPC 响应。
    Json {
        status: u16,
        body: String,
        session_id: Option<String>,
    },
    /// 通知类消息按 MCP Streamable HTTP 规范返回 202 Accepted。
    Accepted { session_id: Option<String> },
}

/// 方法处理器 Future 类型。
type MethodFuture<'a> = Pin<Box<dyn Future<Output = MethodOutcome> + Send + 'a>>;
/// 方法处理器函数指针类型（表驱动，无巨型 match）。
type MethodHandler = for<'a> fn(&'a McpProtocol, &'a Value, Option<&'a str>) -> MethodFuture<'a>;

/// 单个 JSON-RPC 请求的执行结果。
struct MethodOutcome {
    result: Result<Value, RpcError>,
    session_id: Option<String>,
}

/// 标准 JSON-RPC 2.0 错误对象。
struct RpcError {
    code: i64,
    message: String,
}

/// MCP 协议核心：持有宿主端口、工具注册表、拆卡会话与客户端会话表。
pub(crate) struct McpProtocol {
    host: Arc<dyn McpHost>,
    tools: Vec<McpToolEntry>,
    generation: GenerationStore,
    sessions: Mutex<HashMap<String, Instant>>,
}

impl McpProtocol {
    /// 构建绑定指定宿主端口的 MCP 协议处理器。
    pub(crate) fn new(host: Arc<dyn McpHost>) -> Self {
        Self {
            host,
            tools: tools::registry(),
            generation: GenerationStore::default(),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// 切库或关闭 Vault 时清理所有临时拆卡会话，避免跨库误用旧快照。
    pub(crate) async fn reset_vault_state(&self) {
        self.generation.clear().await;
    }

    /// 客户端显式 `DELETE /mcp` 时移除对应会话记录。
    pub(crate) async fn close_session(&self, session_id: &str) {
        self.sessions.lock().await.remove(session_id);
    }

    /// 处理单次 `POST /mcp` 的 JSON-RPC 请求或通知正文。
    pub(crate) async fn handle_post(&self, body: &[u8], session_id: Option<&str>) -> HttpOutcome {
        let payload: Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(_) => {
                return HttpOutcome::Json {
                    status: 400,
                    body: rpc_error(Value::Null, -32700, "JSON 解析失败").to_string(),
                    session_id: session_id.map(str::to_string),
                };
            }
        };
        let Some(object) = payload.as_object() else {
            return HttpOutcome::Json {
                status: 400,
                body: rpc_error(Value::Null, -32600, "JSON-RPC 请求必须是对象").to_string(),
                session_id: session_id.map(str::to_string),
            };
        };
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return HttpOutcome::Json {
                status: 400,
                body: rpc_error(
                    object.get("id").cloned().unwrap_or(Value::Null),
                    -32600,
                    "jsonrpc 字段必须为 2.0",
                )
                .to_string(),
                session_id: session_id.map(str::to_string),
            };
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return HttpOutcome::Json {
                status: 400,
                body: rpc_error(
                    object.get("id").cloned().unwrap_or(Value::Null),
                    -32600,
                    "缺少 method 字段",
                )
                .to_string(),
                session_id: session_id.map(str::to_string),
            };
        };

        // 若客户端携带了 Mcp-Session-Id，非 initialize 请求必须命中有效会话，已注销/未知会话按规范返回 404。
        if method != "initialize" {
            if let Some(sid) = session_id {
                if !self.touch_session(sid).await {
                    return HttpOutcome::Json {
                        status: 404,
                        body: rpc_error(
                            object.get("id").cloned().unwrap_or(Value::Null),
                            -32001,
                            "MCP 会话不存在或已关闭，请重新调用 initialize",
                        )
                        .to_string(),
                        session_id: None,
                    };
                }
            }
        }

        // 没有 id 属于 JSON-RPC 通知（如 notifications/initialized），返回 202 Accepted。
        let Some(id) = object.get("id").cloned() else {
            return HttpOutcome::Accepted {
                session_id: session_id.map(str::to_string),
            };
        };

        let params = object.get("params").cloned().unwrap_or_else(|| json!({}));

        let handlers: &[(&str, MethodHandler)] = &[
            ("initialize", handle_initialize),
            ("ping", handle_ping),
            ("tools/list", handle_tools_list),
            ("tools/call", handle_tools_call),
            ("resources/list", handle_resources_list),
            ("resources/templates/list", handle_resource_templates_list),
            ("resources/read", handle_resources_read),
            ("prompts/list", handle_prompts_list),
            ("prompts/get", handle_prompts_get),
        ];

        let Some((_, handler)) = handlers.iter().find(|(name, _)| *name == method) else {
            return HttpOutcome::Json {
                status: 200,
                body: rpc_error(id, -32601, &format!("不支持的 MCP 方法：{method}")).to_string(),
                session_id: session_id.map(str::to_string),
            };
        };

        let outcome = handler(self, &params, session_id).await;
        let out_session = outcome
            .session_id
            .or_else(|| session_id.map(str::to_string));
        let body = match outcome.result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
            Err(error) => rpc_error(id, error.code, &error.message).to_string(),
        };
        HttpOutcome::Json {
            status: 200,
            body,
            session_id: out_session,
        }
    }

    /// 创建新的 MCP 会话并淘汰过期与最旧条目以控制内存上限。
    async fn register_session(&self) -> String {
        let id = uuid::Uuid::now_v7().to_string();
        let now = Instant::now();
        let mut guard = self.sessions.lock().await;
        guard.retain(|_, time| now.duration_since(*time) <= SESSION_TTL);
        if guard.len() >= MAX_SESSIONS {
            if let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, time)| **time)
                .map(|(key, _)| key.clone())
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(id.clone(), now);
        id
    }

    /// 校验并刷新已存在会话的活跃时间；未知或已过期会话返回 false。
    async fn touch_session(&self, session_id: &str) -> bool {
        let now = Instant::now();
        let mut guard = self.sessions.lock().await;
        guard.retain(|_, time| now.duration_since(*time) <= SESSION_TTL);
        if let Some(slot) = guard.get_mut(session_id) {
            *slot = now;
            true
        } else {
            false
        }
    }
}

/// 协商协议版本、签发 `Mcp-Session-Id` 并返回服务能力与操作规范。
fn handle_initialize<'a>(
    protocol: &'a McpProtocol,
    params: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_PROTOCOL_VERSION);
        let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
            requested
        } else {
            DEFAULT_PROTOCOL_VERSION
        };
        let sid = protocol.register_session().await;
        MethodOutcome {
            result: Ok(json!({
                "protocolVersion": negotiated,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false },
                    "prompts": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "quailcard",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": resources::SERVER_INSTRUCTIONS
            })),
            session_id: Some(sid),
        }
    })
}

/// 心跳探活。
fn handle_ping<'a>(_: &'a McpProtocol, _: &'a Value, _: Option<&'a str>) -> MethodFuture<'a> {
    Box::pin(async move {
        MethodOutcome {
            result: Ok(json!({})),
            session_id: None,
        }
    })
}

/// 返回全部已注册工具清单。
fn handle_tools_list<'a>(
    protocol: &'a McpProtocol,
    _: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        MethodOutcome {
            result: Ok(tools::list_payload(&protocol.tools)),
            session_id: None,
        }
    })
}

/// 路由执行指定工具，将业务错误封装为 MCP `isError: true` 内容块。
fn handle_tools_call<'a>(
    protocol: &'a McpProtocol,
    params: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return MethodOutcome {
                result: Err(RpcError {
                    code: -32602,
                    message: "缺少工具名称 name".to_string(),
                }),
                session_id: None,
            };
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let context = McpToolContext {
            host: protocol.host.as_ref(),
            generation: &protocol.generation,
        };
        let result = match tools::invoke(&protocol.tools, &context, name, &arguments).await {
            Ok(output) => {
                // 使用紧凑 JSON 序列化以减少 30%–60% 无效缩进 Token。
                let text = serde_json::to_string(&output.value)
                    .unwrap_or_else(|_| output.value.to_string());
                let mut content = vec![json!({ "type": "text", "text": text })];
                for image in output.images {
                    content.push(json!({
                        "type": "image",
                        "data": image.data_base64,
                        "mimeType": image.mime_type
                    }));
                }
                Ok(json!({
                    "content": content,
                    "isError": false
                }))
            }
            Err(ToolInvokeError::UnknownTool(missing)) => Err(RpcError {
                code: -32602,
                message: format!("未知工具：{missing}"),
            }),
            Err(ToolInvokeError::Execution(error)) => {
                let text = json!({
                    "ok": false,
                    "error": { "code": error.code, "message": error.message }
                })
                .to_string();
                Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": true
                }))
            }
        };
        MethodOutcome {
            result,
            session_id: None,
        }
    })
}

/// 返回静态资源清单。
fn handle_resources_list<'a>(
    _: &'a McpProtocol,
    _: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        MethodOutcome {
            result: Ok(resources::list_resources()),
            session_id: None,
        }
    })
}

/// 返回资源模板清单（兼容探测 `resources/templates/list` 的 MCP 客户端）。
fn handle_resource_templates_list<'a>(
    _: &'a McpProtocol,
    _: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        MethodOutcome {
            result: Ok(json!({ "resourceTemplates": [] })),
            session_id: None,
        }
    })
}

/// 按 URI 读取只读资源。
fn handle_resources_read<'a>(
    protocol: &'a McpProtocol,
    params: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return MethodOutcome {
                result: Err(RpcError {
                    code: -32602,
                    message: "缺少资源 URI".to_string(),
                }),
                session_id: None,
            };
        };
        let result = resources::read_resource(protocol.host.as_ref(), uri)
            .await
            .map_err(|error| RpcError {
                code: if error.code == "RESOURCE_NOT_FOUND" {
                    -32002
                } else {
                    -32000
                },
                message: format!("{}: {}", error.code, error.message),
            });
        MethodOutcome {
            result,
            session_id: None,
        }
    })
}

/// 返回提示词模板清单。
fn handle_prompts_list<'a>(
    _: &'a McpProtocol,
    _: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        MethodOutcome {
            result: Ok(resources::list_prompts()),
            session_id: None,
        }
    })
}

/// 按名称渲染提示词内容。
fn handle_prompts_get<'a>(
    _: &'a McpProtocol,
    params: &'a Value,
    _: Option<&'a str>,
) -> MethodFuture<'a> {
    Box::pin(async move {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return MethodOutcome {
                result: Err(RpcError {
                    code: -32602,
                    message: "缺少提示词名称 name".to_string(),
                }),
                session_id: None,
            };
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let result = resources::get_prompt(name, &arguments).map_err(|error| RpcError {
            code: -32602,
            message: format!("{}: {}", error.code, error.message),
        });
        MethodOutcome {
            result,
            session_id: None,
        }
    })
}

/// 组装标准 JSON-RPC 2.0 错误对象。
fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}
