//! 在线 ASR 失败诊断。只提取错误字段和请求标识，绝不转发响应原文到前端。

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use reqwest::{header::HeaderMap, Response};
use serde_json::Value;
use zeroize::Zeroizing;

const MAX_ERROR_BYTES: usize = 8 * 1024;
const MAX_MESSAGE_CHARS: usize = 256;
const REQUEST_HEADERS: [&str; 5] = [
    "x-request-id",
    "request-id",
    "x-ds-request-id",
    "x-ds-trace-id",
    "x-trace-id",
];

/// 已经收到 HTTP 错误后，至多再等一秒。读取失败、超限或超时都保留原状态和响应头标识。
pub(super) async fn http_error(mut response: Response, api_key: &str) -> String {
    let mut body = Zeroizing::new(Vec::new());
    let read = async {
        while let Some(chunk) = response.chunk().await.map_err(|_| "read_failed")? {
            if chunk.len() > MAX_ERROR_BYTES - body.len() {
                return Err("too_large");
            }
            body.extend_from_slice(&chunk);
        }
        Ok(())
    };
    let result = tokio::time::timeout(Duration::from_secs(1), read)
        .await
        .unwrap_or(Err("timeout"));
    let content = result.map(|()| body.as_slice());
    error_detail(response.headers(), content, api_key)
}

/// 支持标准 error 对象和网关顶层错误。残缺 JSON、HTML 和二进制内容不作为文本兜底输出。
fn error_detail(headers: &HeaderMap, body: Result<&[u8], &str>, api_key: &str) -> String {
    let (kind, value) = match body {
        Err(reason) => (reason, Value::Null),
        Ok(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => ("empty", Value::Null),
        Ok(bytes) => match serde_json::from_slice(bytes) {
            Ok(json) => ("json", json),
            Err(_) => match std::str::from_utf8(bytes).map(str::trim) {
                Ok(text) if !text.starts_with(['<', '{', '[', '"']) && !text.contains('\0') => {
                    ("text", Value::String(text.to_owned()))
                }
                _ => ("unrecognized", Value::Null),
            },
        },
    };
    let error = &value["error"];
    let field = |name: &str| error.get(name).or_else(|| value.get(name));
    let request_id = ["request_id", "requestId"]
        .into_iter()
        .filter_map(|name| field(name)?.as_str())
        .chain(
            REQUEST_HEADERS
                .into_iter()
                .filter_map(|name| headers.get(name)?.to_str().ok()),
        )
        .find(|id| valid_id(id, api_key))
        .unwrap_or("-");
    let identifier = |name| match field(name) {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) if valid_id(s, api_key) => s.clone(),
        _ => "-".to_owned(),
    };
    let message = field("message")
        .and_then(Value::as_str)
        .or_else(|| field("detail")?.as_str())
        .or_else(|| field("msg")?.as_str())
        .or_else(|| error.as_str())
        .or_else(|| value.as_str())
        .unwrap_or("-");
    format!(
        "request_id={request_id} body={kind} code={} type={} message={:?}",
        identifier("code"),
        identifier("type"),
        safe_message(message, api_key)
    )
}

/// 请求标识与错误码也来自外部，只允许短标识符，拒绝凭据回显和日志注入。
fn valid_id(id: &str, api_key: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && (api_key.is_empty() || !id.contains(api_key))
        && !id.to_ascii_lowercase().starts_with("sk-")
        && !id.starts_with("UklGR")
        && !id.starts_with("T2dnUw")
        && !id.starts_with("eyJ")
}

/// 先移除凭据、链接、音频及转写回显，再按字符截断。调用处用 Debug 转义引号和控制字符。
fn safe_message(message: &str, api_key: &str) -> String {
    static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)authorization|bearer\s|basic\s|\bsk-|cookie|api[-_ ]?key|token|passw(?:or)?d|secret|密钥|令牌|密码",
            r#"|(?:key|signature|transcript|text|prompt|audio_base64)["']?\s*[:=：]|https?://|base64|UklGR|T2dnUw|eyJ[a-z0-9_-]+\.|[a-z0-9+/_-]{48,}"#,
        ))
        .expect("ASR 日志脱敏规则应合法")
    });
    let end = PRIVATE.find(message).map_or(message.len(), |m| m.start());
    let end = if api_key.is_empty() {
        end
    } else {
        message.find(api_key).map_or(end, |pos| end.min(pos))
    };
    let mut chars = message[..end].trim().chars();
    let mut preview: String = chars.by_ref().take(MAX_MESSAGE_CHARS).collect();
    if chars.next().is_some() {
        preview.push('…');
    } else if end < message.len() {
        preview.push_str("[redacted]");
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 请求标识优先取自错误体，未选中的转写字段和回显的凭据不能进入日志。
    fn extracts_error_without_echoing_private_fields() {
        let body = br#"{
            "request_id":"r-123", "text":"private",
            "error":{"code":"bad_audio", "type":"invalid_request_error",
                     "message":"Invalid WAV\nformat. Authorization: Bearer private"}
        }"#;
        let mut headers = HeaderMap::new();
        headers.insert("x-request-id", "fallback".parse().unwrap());
        let line = error_detail(&headers, Ok(body), "");
        assert!(
            line.contains("request_id=r-123 body=json code=bad_audio type=invalid_request_error")
        );
        assert!(line.contains(r"Invalid WAV\nformat.[redacted]"));
        assert!(!line.contains(['\n', '\r']));
        assert!(!line.contains("private"));
    }

    #[test]
    /// 各字段分别检查实际密钥，对纯文本和缺失的响应体保留响应头的请求标识。
    fn handles_fallbacks_and_redaction() {
        let mut headers = HeaderMap::new();
        headers.insert("x-ds-trace-id", "trace-1".parse().unwrap());
        let body = br#"{"request_id":"hidden","code":"hidden","message":"error hidden"}"#;
        let line = error_detail(&headers, Ok(body), "hidden");
        assert!(!line.contains("hidden"));
        assert!(line.contains("request_id=trace-1"));
        let text = error_detail(&headers, Ok(b"Missing file"), "");
        assert!(text.contains("Missing file"));
        assert!(
            error_detail(&headers, Err("timeout"), "").contains("request_id=trace-1 body=timeout")
        );
        for bytes in [b"".as_slice(), b"<html>private", b"{\"message\":\"private"] {
            assert!(!error_detail(&headers, Ok(bytes), "").contains("private"));
        }
    }

    #[test]
    /// 消息按字符截断，避免大段回显和多字节文本切片错误。
    fn bounds_message_and_omits_audio() {
        let text = safe_message(&"音".repeat(300), "");
        assert_eq!(text.chars().count(), MAX_MESSAGE_CHARS + 1);
        assert!(text.ends_with('…'));
        assert_eq!(
            safe_message("bad file UklGRpayload", ""),
            "bad file[redacted]"
        );
    }
}
