//! 基于 tokio 的零重依赖 HTTP/1.1 传输层，用于承载本机 MCP Streamable HTTP 端点。
//!
//! 仅监听 127.0.0.1 回环地址，具备连接数上限、请求头/体体积上限、超时控制、
//! chunked 传输解码以及 Host/Origin 与 Bearer Token 防护。

use std::{collections::HashMap, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Notify, Semaphore},
    time::timeout,
};

use super::{
    auth::{is_valid_host, is_valid_origin, McpTokenStore},
    protocol::{HttpOutcome, McpProtocol},
};

/// 请求头最大字节数（16 KiB）。
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// 请求体最大字节数（2 MiB，覆盖 256 KiB 笔记与结构化卡组并防 OOM）。
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// 单次读取请求头与正文的超时时长。
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// 最大并发连接数。
const MAX_CONCURRENT_CONNECTIONS: usize = 64;

/// 已解析的最小 HTTP/1.1 请求。
#[derive(Debug)]
struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

/// 单次 HTTP 响应载荷。
#[derive(Debug)]
struct HttpResponse {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    /// 构造带 JSON 正文的响应。
    fn json(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            headers: vec![(
                "Content-Type".to_string(),
                "application/json; charset=utf-8".to_string(),
            )],
            body: body.into_bytes(),
        }
    }

    /// 构造空正文响应（如 202 Accepted / 204 No Content）。
    fn empty(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// 追加单个响应头。
    fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

/// 驱动已绑定的回环监听循环，直到收到停机信号。
pub(crate) async fn serve_loop(
    listener: TcpListener,
    port: u16,
    require_auth: bool,
    tokens: Arc<McpTokenStore>,
    protocol: Arc<McpProtocol>,
    shutdown: Arc<Notify>,
) {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    loop {
        let accepted = tokio::select! {
            biased;
            _ = shutdown.notified() => break,
            result = listener.accept() => result,
        };
        let (stream, _) = match accepted {
            Ok(pair) => pair,
            Err(_) => continue,
        };
        let Ok(permit) = semaphore.clone().try_acquire_owned() else {
            let mut stream = stream;
            let _ = write_response(
                &mut stream,
                HttpResponse::json(
                    503,
                    "Service Unavailable",
                    r#"{"error":"MCP 服务连接已满，请稍后重试"}"#.to_string(),
                ),
            )
            .await;
            continue;
        };
        let tokens = tokens.clone();
        let protocol = protocol.clone();
        tokio::spawn(async move {
            let _permit = permit;
            handle_connection(stream, port, require_auth, tokens, protocol).await;
        });
    }
}

/// 处理单个 HTTP 连接：解析请求、校验安全边界、分发至 MCP 协议层并写出响应。
async fn handle_connection(
    mut stream: TcpStream,
    port: u16,
    require_auth: bool,
    tokens: Arc<McpTokenStore>,
    protocol: Arc<McpProtocol>,
) {
    let request = match timeout(READ_TIMEOUT, read_http_request(&mut stream)).await {
        Ok(Ok(request)) => request,
        Ok(Err(response)) => {
            let _ = write_response(&mut stream, response).await;
            return;
        }
        Err(_) => {
            let _ = write_response(
                &mut stream,
                HttpResponse::json(
                    408,
                    "Request Timeout",
                    r#"{"error":"请求读取超时"}"#.to_string(),
                ),
            )
            .await;
            return;
        }
    };
    let response = dispatch_request(request, port, require_auth, &tokens, &protocol).await;
    let _ = tokio::time::timeout(READ_TIMEOUT, write_response(&mut stream, response)).await;
}

/// 执行 Host/Origin 防护、Bearer Token 校验和 `/mcp` 路由分发。
async fn dispatch_request(
    request: HttpRequest,
    port: u16,
    require_auth: bool,
    tokens: &McpTokenStore,
    protocol: &McpProtocol,
) -> HttpResponse {
    let origin = request.headers.get("origin").cloned();
    if !is_valid_host(request.headers.get("host").map(String::as_str), port)
        || !is_valid_origin(origin.as_deref())
    {
        return HttpResponse::json(
            403,
            "Forbidden",
            r#"{"error":"仅允许本机回环来源访问 QuailCard MCP"}"#.to_string(),
        );
    }
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or(&request.path)
        .trim_end_matches('/');
    if path != "/mcp" {
        return HttpResponse::json(
            404,
            "Not Found",
            r#"{"error":"MCP 端点路径应为 /mcp"}"#.to_string(),
        );
    }
    if request.method == "OPTIONS" {
        let mut resp =
            HttpResponse::empty(204, "No Content").with_header("Allow", "POST, DELETE, OPTIONS");
        if let Some(allowed_origin) = origin {
            resp = resp
                .with_header("Access-Control-Allow-Origin", allowed_origin)
                .with_header("Access-Control-Allow-Methods", "POST, DELETE, OPTIONS")
                .with_header(
                    "Access-Control-Allow-Headers",
                    "Authorization, Content-Type, Mcp-Session-Id",
                )
                .with_header("Access-Control-Expose-Headers", "Mcp-Session-Id")
                .with_header("Vary", "Origin");
        }
        return resp;
    }
    let attach_cors = |mut resp: HttpResponse| -> HttpResponse {
        if let Some(ref allowed_origin) = origin {
            resp = resp
                .with_header("Access-Control-Allow-Origin", allowed_origin.clone())
                .with_header("Access-Control-Expose-Headers", "Mcp-Session-Id")
                .with_header("Vary", "Origin");
        }
        resp
    };
    if require_auth
        && !tokens.verify_header(request.headers.get("authorization").map(String::as_str))
    {
        return attach_cors(
            HttpResponse::json(
                401,
                "Unauthorized",
                r#"{"error":"缺少或无效的 Bearer Token"}"#.to_string(),
            )
            .with_header("WWW-Authenticate", r#"Bearer realm="QuailCard MCP""#),
        );
    }

    let session_id = request
        .headers
        .get("mcp-session-id")
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty());

    let response = match request.method.as_str() {
        "POST" => {
            let outcome = protocol.handle_post(&request.body, session_id).await;
            match outcome {
                HttpOutcome::Json {
                    status,
                    body,
                    session_id,
                } => {
                    let mut response = HttpResponse::json(status, reason_phrase(status), body);
                    if let Some(sid) = session_id {
                        response = response.with_header("Mcp-Session-Id", sid);
                    }
                    response
                }
                HttpOutcome::Accepted { session_id } => {
                    let mut response = HttpResponse::empty(202, "Accepted");
                    if let Some(sid) = session_id {
                        response = response.with_header("Mcp-Session-Id", sid);
                    }
                    response
                }
            }
        }
        "DELETE" => {
            if let Some(sid) = session_id {
                protocol.close_session(sid).await;
            }
            HttpResponse::empty(204, "No Content")
        }
        "GET" => HttpResponse::json(
            405,
            "Method Not Allowed",
            r#"{"error":"本服务使用 Streamable HTTP POST 响应，不开启 GET SSE 流"}"#.to_string(),
        )
        .with_header("Allow", "POST, DELETE, OPTIONS"),
        _ => HttpResponse::json(
            405,
            "Method Not Allowed",
            r#"{"error":"不支持的 HTTP 方法"}"#.to_string(),
        )
        .with_header("Allow", "POST, DELETE, OPTIONS"),
    };
    attach_cors(response)
}

/// 解析单个 HTTP/1.1 请求（支持 `Content-Length` 与 `Transfer-Encoding: chunked`）。
async fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, HttpResponse> {
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buffer) {
            break pos;
        }
        if buffer.len() >= MAX_HEADER_BYTES {
            return Err(HttpResponse::json(
                431,
                "Request Header Fields Too Large",
                r#"{"error":"HTTP 请求头过大"}"#.to_string(),
            ));
        }
        let read = stream.read(&mut chunk).await.map_err(|_| bad_request())?;
        if read == 0 {
            return Err(bad_request());
        }
        buffer.extend_from_slice(&chunk[..read]);
    };

    let header_bytes = &buffer[..header_end];
    let header_text = std::str::from_utf8(header_bytes).map_err(|_| bad_request())?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().ok_or_else(bad_request)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or_else(bad_request)?.to_ascii_uppercase();
    let path = parts.next().ok_or_else(bad_request)?.to_string();
    let version = parts.next().ok_or_else(bad_request)?;
    if !version.starts_with("HTTP/1.") {
        return Err(HttpResponse::json(
            505,
            "HTTP Version Not Supported",
            r#"{"error":"仅支持 HTTP/1.x"}"#.to_string(),
        ));
    }

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or_else(bad_request)?;
        let key = name.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        headers.insert(key, value);
    }

    let mut remaining = buffer.split_off(header_end + 4);
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));

    let body = if is_chunked {
        read_chunked_body(stream, &mut remaining).await?
    } else if let Some(len_str) = headers.get("content-length") {
        let len: usize = len_str.parse().map_err(|_| bad_request())?;
        if len > MAX_BODY_BYTES {
            return Err(payload_too_large());
        }
        while remaining.len() < len {
            let read = stream.read(&mut chunk).await.map_err(|_| bad_request())?;
            if read == 0 {
                return Err(bad_request());
            }
            remaining.extend_from_slice(&chunk[..read]);
        }
        remaining.truncate(len);
        remaining
    } else {
        Vec::new()
    };

    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

/// 读取并解码 `Transfer-Encoding: chunked` 请求体，严格受 `MAX_BODY_BYTES` 限制。
async fn read_chunked_body(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
) -> Result<Vec<u8>, HttpResponse> {
    let mut output = Vec::new();
    let mut scratch = [0u8; 4096];
    let mut cursor = 0usize;

    loop {
        let line_end = loop {
            if let Some(rel) = find_crlf(&buf[cursor..]) {
                break cursor + rel;
            }
            if buf.len() - cursor > 128 {
                return Err(bad_request());
            }
            let read = stream.read(&mut scratch).await.map_err(|_| bad_request())?;
            if read == 0 {
                return Err(bad_request());
            }
            buf.extend_from_slice(&scratch[..read]);
        };
        let size_line = std::str::from_utf8(&buf[cursor..line_end]).map_err(|_| bad_request())?;
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_part, 16).map_err(|_| bad_request())?;
        cursor = line_end + 2;
        if size == 0 {
            break;
        }
        if output.len().saturating_add(size) > MAX_BODY_BYTES {
            return Err(payload_too_large());
        }
        let needed = cursor.saturating_add(size).saturating_add(2);
        while buf.len() < needed {
            let read = stream.read(&mut scratch).await.map_err(|_| bad_request())?;
            if read == 0 {
                return Err(bad_request());
            }
            buf.extend_from_slice(&scratch[..read]);
        }
        output.extend_from_slice(&buf[cursor..cursor + size]);
        if &buf[cursor + size..cursor + size + 2] != b"\r\n" {
            return Err(bad_request());
        }
        cursor += size + 2;
        if cursor > 64 * 1024 {
            buf.drain(..cursor);
            cursor = 0;
        }
    }
    Ok(output)
}

/// 查找 HTTP 请求头结束分隔符 `\r\n\r\n` 的起始偏移。
fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

/// 查找单行结束符 `\r\n` 的起始偏移。
fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|window| window == b"\r\n")
}

/// 写出 HTTP/1.1 响应并显式关闭连接，避免长连接粘包。
async fn write_response(stream: &mut TcpStream, response: HttpResponse) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        response.reason,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !response.body.is_empty() {
        stream.write_all(&response.body).await?;
    }
    stream.flush().await
}

/// 构造统一的 400 Bad Request 错误响应。
fn bad_request() -> HttpResponse {
    HttpResponse::json(
        400,
        "Bad Request",
        r#"{"error":"HTTP 请求格式无效"}"#.to_string(),
    )
}

/// 构造统一的 413 Payload Too Large 错误响应。
fn payload_too_large() -> HttpResponse {
    HttpResponse::json(
        413,
        "Payload Too Large",
        r#"{"error":"MCP 请求体超过 2 MiB 上限"}"#.to_string(),
    )
}

/// 映射常用 HTTP 状态短语。
fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    }
}
