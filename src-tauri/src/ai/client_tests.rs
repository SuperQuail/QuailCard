use super::super::ToolDefinition;
use super::*;
use crate::models::{ProviderModel, DEFAULT_MAX_OUTPUT_TOKENS};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

/// 创建协议请求测试使用的供应商配置。
fn test_config(protocol: &str, base_url: &str, max_output_tokens: Option<u32>) -> ProviderConfig {
    ProviderConfig {
        id: "provider".to_string(),
        protocol: protocol.to_string(),
        model: "test-model".to_string(),
        base_url: base_url.to_string(),
        secret_ref: None,
        auth_type: None,
        oauth_account_id: None,
        provider_type: "api".to_string(),
        supports_vision: false,
        models: vec![ProviderModel {
            id: "test-model".to_string(),
            max_output_tokens,
            ..Default::default()
        }],
    }
}

/// 创建协议请求测试使用的工具定义。
fn test_tool() -> ToolDefinition {
    ToolDefinition {
        name: "emit_result",
        description: "输出测试结果",
        input_schema: json!({
            "type": "object",
            "properties": { "value": { "type": "string" } },
            "required": ["value"],
            "additionalProperties": false
        }),
    }
}

/// 按 Content-Length 读完请求，避免 HTTP 头与 JSON 正文分包时遗漏额度。
async fn read_model_request(socket: &mut TcpStream) -> Value {
    let mut reader = BufReader::new(socket);
    let mut content_length = None;
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader.read_line(&mut line).await.expect("读取请求头失败");
        assert!(bytes > 0, "请求头提前结束");
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = Some(value.trim().parse::<usize>().expect("请求长度无效"));
            }
        }
    }
    let mut body = vec![0; content_length.expect("请求应携带 Content-Length")];
    reader
        .read_exact(&mut body)
        .await
        .expect("读取请求正文失败");
    serde_json::from_slice(&body).expect("请求正文应为 JSON")
}

/// 对每次真实请求核对输出额度，再返回指定的 Chat 工具流。
async fn serve_checked_stream(listener: TcpListener, limits: &[u32], event: Value) {
    let body = format!("data: {event}\n\ndata: [DONE]\n\n");
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    for limit in limits {
        let (mut socket, _) = listener.accept().await.expect("接收测试请求失败");
        assert_eq!(read_model_request(&mut socket).await["max_tokens"], *limit);
        socket
            .write_all(response.as_bytes())
            .await
            .expect("写入测试响应失败");
    }
}

/// 分段缓慢推送合法 SSE：单次事件间隔远小于空闲上限，但总时长超过它。
async fn serve_slow_text_stream(listener: TcpListener, response_count: usize) {
    let segments = [
        "data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n",
        "data: [DONE]\n\n",
    ];
    let total: usize = segments.iter().map(|segment| segment.len()).sum();
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
    );
    for _ in 0..response_count {
        let (mut socket, _) = listener.accept().await.expect("接收测试请求失败");
        assert_eq!(
            read_model_request(&mut socket).await["max_tokens"],
            DEFAULT_MAX_OUTPUT_TOKENS
        );
        socket
            .write_all(header.as_bytes())
            .await
            .expect("写入响应头失败");
        for segment in segments {
            tokio::time::sleep(Duration::from_millis(150)).await;
            socket
                .write_all(segment.as_bytes())
                .await
                .expect("写入流式响应失败");
        }
    }
}

#[tokio::test]
/// 连续输出可以超过空闲上限的总时长；只有流真正空闲才判超时。
async fn continuous_stream_is_not_killed_by_total_time() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定测试端口失败");
    let address = listener.local_addr().expect("读取测试地址失败");
    let server = tokio::spawn(serve_slow_text_stream(listener, 4));
    let client = ProviderGateway::new().expect("创建客户端失败");
    let tool = test_tool();
    let config = test_config("OpenAI Compatible", &format!("http://{address}/v1"), None);
    let error = client
        .call_tool(
            &config,
            "secret",
            ToolRequest {
                trace_id: "idle-test",
                turn: 1,
                system_prompt: "必须调用工具",
                user_prompt: "调用 emit_result",
                images: &[],
                tool: &tool,
                timeout: Duration::from_millis(500),
            },
        )
        .await
        .unwrap_err();
    // 旧实现按整请求 500ms 上限会在这里返回 PROVIDER_TIMEOUT。
    assert_eq!(error.code, "PROVIDER_TOOL_NOT_CALLED");
    server.await.expect("测试服务任务失败");
}

#[test]
/// 公网 HTTP 和携带查询参数的地址会被拒绝。
fn rejects_unsafe_base_urls() {
    assert!(normalize_base_url("http://example.com/v1").is_err());
    assert!(normalize_base_url("https://example.com/v1?token=x").is_err());
    assert_eq!(
        normalize_base_url("http://localhost:11434/v1").unwrap(),
        "http://localhost:11434/v1/"
    );
}

#[test]
/// 工具缺失只允许首次请求后的三次额外重试。
fn limits_missing_tool_retries() {
    let error = CommandError::provider("PROVIDER_TOOL_NOT_CALLED", "没有工具调用");
    assert!(retry_missing_tool(0, &error));
    assert!(retry_missing_tool(1, &error));
    assert!(retry_missing_tool(2, &error));
    assert!(!retry_missing_tool(3, &error));
    let other = CommandError::provider("PROVIDER_REQUEST_FAILED", "请求失败");
    assert!(!retry_missing_tool(0, &other));
}

#[tokio::test]
/// 单工具首次无调用后会额外发起三次网络请求，每次均采用选中模型的输出额度。
async fn retries_missing_tool_response_three_times() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定测试端口失败");
    let address = listener.local_addr().expect("读取测试地址失败");
    let event = json!({"choices":[{"delta":{"content":"没有调用工具"},"finish_reason":"stop"}]});
    let server = tokio::spawn(serve_checked_stream(listener, &[16_384; 4], event));
    let client = ProviderGateway::new().expect("创建客户端失败");
    let tool = test_tool();
    let config = test_config(
        "OpenAI Compatible",
        &format!("http://{address}/v1"),
        Some(16_384),
    );
    let error = client
        .call_tool(
            &config,
            "secret",
            ToolRequest {
                trace_id: "retry-test",
                turn: 1,
                system_prompt: "必须调用工具",
                user_prompt: "调用 emit_result",
                images: &[],
                tool: &tool,
                timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "PROVIDER_TOOL_NOT_CALLED");
    server.await.expect("测试服务任务失败");
}

#[tokio::test]
/// 同一供应商的常规多工具请求沿用模型额度，连接探测只申请确认所需的额度。
async fn multi_tool_uses_model_limit_and_probe_uses_64() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let event = json!({"choices": [{
        "delta": {"tool_calls": [{
            "index": 0,
            "id": "test",
            "function": {"name": "confirm_connection", "arguments": json!({"ok": true}).to_string()}
        }]},
        "finish_reason": "tool_calls"
    }]});
    let server = tokio::spawn(serve_checked_stream(listener, &[8_192, 64], event));
    let config = test_config(
        "OpenAI Compatible",
        &format!("http://{address}/v1"),
        Some(8_192),
    );
    let client = ProviderGateway::new().unwrap();
    let tools = [test_tool(), connection_tool()];
    client
        .call_multi_tool_with_delta(
            &config,
            "secret",
            MultiToolRequest {
                trace_id: "multi-limit-test",
                turn: 1,
                system_prompt: "选择工具",
                user_prompt: "调用 confirm_connection",
                images: &[],
                tools: &tools,
                history: &[],
                timeout: Duration::from_secs(5),
            },
            None,
        )
        .await
        .expect("多工具调用失败");
    client.test_connection(&config, "secret").await.unwrap();
    server.await.expect("测试服务任务失败");
}
