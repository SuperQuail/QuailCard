//! 仅用于工具业务数据的展示副本。先按字段删除私有协议，再对正文脱敏并控制展开开销。
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;

const HIDDEN: &str = "[已脱敏]";
const LIMIT: usize = 512 * 1024;
const MAX_NODES: usize = 32_768;

// 授权头与 Cookie 可以包含空格和多个键值对，整行隐藏。处理正文里的配置片段时也不保留凭据前缀。
static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?ix)(?:"#,
        r#"(?:authorization|set-cookie|cookie|x-api-key|proxy-authorization)\s*["']?\s*[:=]\s*[^\r\n]+"#,
        r#"|-----BEGIN[^\r\n-]*PRIVATE\sKEY-----[\s\S]*?(?:-----END[^\r\n-]*PRIVATE\sKEY-----|\z)"#,
        r#"|(?:secret|private|access|auth)[-_\s]?key\s*["']?\s*[:=：]\s*[^\r\n]+"#,
        r#"|(?:api[-_\s]?key|access[-_\s]?token|refresh[-_\s]?token|id_token|token|password|passwd|secret|signature|sessionid|sessdata|密码|密钥|令牌)\s*["']?\s*[:=：]\s*(?:"[^"\r\n]*"|'[^'\r\n]*'|[^\s,;，。]+)"#,
        r#"|\b(?:bearer|basic)\s+[a-z0-9+._~=/\-]+"#,
        r#"|\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AKIA|AIza)[a-z0-9_./+\-=]+"#,
        r#"|\beyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+"#,
        r#"|(?:https?|wss?|ftp)://[^\s<>"']*(?:[?@\#])[^\s<>"']*"#,
        r#"|(?:\b[a-z]:[\\/]|\\\\[^\\\s]+\\|/(?:users|home|var|etc|root|tmp|mnt|opt)/)[^\r\n"'<>]*"#,
        r#"|data:[^,\s]+,\S+|[a-z0-9+/]{2048,}={0,2})"#,
    )).expect("工具脱敏规则必须可编译")
});

/// 使用规范化的键名匹配不同协议的大小写与分隔符，不把计费 token 数误当凭据。
fn private_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    matches!(
        normalized.as_str(),
        "auth"
            | "key"
            | "token"
            | "sessionid"
            | "sessionkey"
            | "signedurl"
            | "headers"
            | "raw"
            | "replay"
            | "assistant"
            | "responseitems"
            | "reasoning"
            | "reasoningcontent"
            | "thinking"
            | "system"
            | "systemprompt"
            | "imageurl"
            | "database64"
            | "base64"
            | "credential"
            | "credentials"
            | "sessdata"
            | "密钥"
            | "密码"
            | "令牌"
    ) || [
        "apikey",
        "token",
        "authorization",
        "cookie",
        "password",
        "passwd",
        "secret",
        "signature",
        "privatekey",
        "secretkey",
        "secretaccesskey",
        "credentials",
        "credential",
        "accesskey",
        "authkey",
        "authheader",
        "signedurl",
        "sessionkey",
        "apikeyvalue",
        "密钥",
        "密码",
        "令牌",
    ]
    .iter()
    .any(|suffix| normalized.ends_with(suffix))
}

/// 结构化的业务正文保留原有换行，避免把带空白的 JSON 重新拼接进日志。
pub(super) fn text(value: &str) -> String {
    SENSITIVE.replace_all(value, HIDDEN).into_owned()
}

/// 只在展示副本内裁剪。上限同时覆盖数组元素数、树深和无换行大文本。
struct Budget {
    bytes: usize,
    nodes: usize,
    truncated: bool,
}

impl Budget {
    /// 先对完整字符串脱敏，截断时按 UTF-8 边界回退，避免截出半个凭据或汉字。
    fn string(&mut self, input: &str) -> String {
        let mut value = text(input);
        if value.len() > self.bytes {
            let mut end = self.bytes;
            while !value.is_char_boundary(end) {
                end -= 1;
            }
            value.truncate(end);
            value.push_str("…[已截断]");
            self.truncated = true;
        }
        self.bytes = self.bytes.saturating_sub(value.len());
        value
    }

    /// 深层结构与宽数组共用单次预算，不能靠嵌套放大载荷。
    fn available(&mut self, depth: usize) -> bool {
        if self.nodes == 0 || self.bytes == 0 || depth >= 24 {
            self.truncated = true;
            return false;
        }
        self.nodes -= 1;
        true
    }

    /// 递归处理数组中的任意嵌套值，隐藏私有字段整棵子树。
    fn project(&mut self, input: &Value, depth: usize) -> Value {
        match input {
            Value::Object(fields) => {
                let mut safe = Map::new();
                for (key, value) in fields {
                    if !self.available(depth) {
                        break;
                    }
                    if key.len() > 256 || SENSITIVE.is_match(key) {
                        safe.insert(HIDDEN.into(), Value::String(HIDDEN.into()));
                        continue;
                    }
                    let label = self.string(key);
                    if private_key(key) {
                        safe.insert(label, Value::String(HIDDEN.into()));
                    } else {
                        safe.insert(label, self.project(value, depth + 1));
                    }
                }
                Value::Object(safe)
            }
            Value::Array(values) => {
                let mut output = Vec::new();
                for value in values {
                    if !self.available(depth) {
                        break;
                    }
                    output.push(self.project(value, depth + 1));
                }
                Value::Array(output)
            }
            Value::String(value) => Value::String(self.string(value)),
            _ => input.clone(),
        }
    }
}

/// 写入和读取两端都经过相同过滤，不能把旧记录中的自定义字段当作可信数据。
pub(super) fn clean(input: &Value) -> (Value, bool) {
    let mut budget = Budget {
        bytes: LIMIT,
        nodes: MAX_NODES,
        truncated: false,
    };
    let safe = budget.project(input, 0);
    (safe, budget.truncated)
}
