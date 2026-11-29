//! 本机 MCP 鉴权与请求源防护：Bearer Token 管理、常量时间比对与 Host/Origin 校验。
//!
//! Token 独立持久化于 `<config_dir>/mcp_token`，不写入 `settings.toml` 也不进入前端 DTO，
//! 内存一律以 `Zeroizing<String>` 持有，避免凭据泄露到日志或错误文案。

use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

use rand::{rngs::OsRng, RngCore};
use zeroize::Zeroizing;

use crate::{error::CommandError, storage::envelope};

/// 本机 MCP Token 文件名（位于应用配置目录）。
const TOKEN_FILE_NAME: &str = "mcp_token";
/// Token 统一前缀，便于外部客户端识别且不携带敏感信息。
const TOKEN_PREFIX: &str = "qc_";
/// 随机熵字节数（32 字节 = 256 bit）。
const TOKEN_BYTES: usize = 32;

/// 管理本机 MCP Bearer Token 的加载、校验与轮换。
pub(crate) struct McpTokenStore {
    path: PathBuf,
    current: RwLock<Zeroizing<String>>,
}

impl McpTokenStore {
    /// 打开或首次生成本机 MCP Bearer Token。
    pub(crate) fn open(config_dir: &Path) -> Result<Self, CommandError> {
        let path = config_dir.join(TOKEN_FILE_NAME);
        let token = match load_existing_token(&path) {
            Some(existing) => existing,
            None => {
                let fresh = generate_token();
                persist_token(&path, &fresh)?;
                fresh
            }
        };
        Ok(Self {
            path,
            current: RwLock::new(token),
        })
    }

    /// 读取当前有效 Token 副本（仅用于后端受控写入剪贴板，禁止放进前端 DTO 或日志）。
    pub(crate) fn current(&self) -> Result<Zeroizing<String>, CommandError> {
        self.current
            .read()
            .map(|guard| Zeroizing::new(guard.as_str().to_string()))
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "MCP 凭据状态锁失效"))
    }

    /// 重新生成并原子落盘新的 Bearer Token，旧 Token 立即失效。
    pub(crate) fn regenerate(&self) -> Result<(), CommandError> {
        let fresh = generate_token();
        persist_token(&self.path, &fresh)?;
        let mut guard = self
            .current
            .write()
            .map_err(|_| CommandError::new("INTERNAL_ERROR", "MCP 凭据状态锁失效"))?;
        *guard = fresh;
        Ok(())
    }

    /// 常量时间校验 HTTP `Authorization: Bearer <token>` 请求头。
    pub(crate) fn verify_header(&self, authorization: Option<&str>) -> bool {
        let Some(header) = authorization else {
            return false;
        };
        let Some(provided) = strip_bearer_prefix(header) else {
            return false;
        };
        let Ok(guard) = self.current.read() else {
            return false;
        };
        constant_time_eq(provided.as_bytes(), guard.as_bytes())
    }
}

/// 生成 256-bit 密码学随机 Bearer Token。
fn generate_token() -> Zeroizing<String> {
    let mut raw = [0u8; TOKEN_BYTES];
    OsRng.fill_bytes(&mut raw);
    let mut text = String::with_capacity(TOKEN_PREFIX.len() + TOKEN_BYTES * 2);
    text.push_str(TOKEN_PREFIX);
    for byte in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut text, "{byte:02x}");
    }
    Zeroizing::new(text)
}

/// 读取已存在的合法 Token；格式异常或缺失时返回 None 以触发重建。
fn load_existing_token(path: &Path) -> Option<Zeroizing<String>> {
    let content = std::fs::read_to_string(path).ok()?;
    let trimmed = content.trim();
    if trimmed.starts_with(TOKEN_PREFIX)
        && trimmed.len() == TOKEN_PREFIX.len() + TOKEN_BYTES * 2
        && trimmed[TOKEN_PREFIX.len()..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        Some(Zeroizing::new(trimmed.to_string()))
    } else {
        None
    }
}

/// 原子写盘并在 Unix 平台收紧文件权限为仅当前用户可读。
fn persist_token(path: &Path, token: &Zeroizing<String>) -> Result<(), CommandError> {
    envelope::write_atomic(path, token.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// 解析大小写不敏感的 `Bearer <token>` 授权头。
fn strip_bearer_prefix(header: &str) -> Option<&str> {
    let trimmed = header.trim();
    let (scheme, token) = trimmed.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token)
}

/// 常量时间字节比对，防止通过响应耗时推测 Token 前缀。
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// 校验 HTTP `Host` 请求头，仅允许本机回环地址与当前端口，防御 DNS Rebinding。
pub(crate) fn is_valid_host(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    let allowed = [
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{port}"),
        "localhost".to_string(),
        format!("localhost:{port}"),
        "[::1]".to_string(),
        format!("[::1]:{port}"),
    ];
    allowed.iter().any(|candidate| candidate == &lower)
}

/// 校验 HTTP `Origin` 请求头：缺省（原生 CLI / 本地客户端）放行；存在时必须为本机回环源。
pub(crate) fn is_valid_origin(origin: Option<&str>) -> bool {
    let Some(origin) = origin.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    let lower = origin.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    // 禁止携带路径、查询串或子域名冒充（如 http://localhost.evil.com）。
    if rest.contains(['/', '?', '#', '@']) {
        return false;
    }
    if let Some(port_part) = rest.strip_prefix("127.0.0.1") {
        return is_empty_or_valid_port(port_part);
    }
    if let Some(port_part) = rest.strip_prefix("localhost") {
        return is_empty_or_valid_port(port_part);
    }
    if let Some(port_part) = rest.strip_prefix("[::1]") {
        return is_empty_or_valid_port(port_part);
    }
    false
}

/// 检查主机名后缀为空或合法的 `:端口` 形式。
fn is_empty_or_valid_port(suffix: &str) -> bool {
    if suffix.is_empty() {
        return true;
    }
    suffix
        .strip_prefix(':')
        .is_some_and(|port| !port.is_empty() && port.parse::<u16>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::testutil::TempDir;

    #[test]
    /// 首次打开生成合法 Token，重开复用同一 Token，轮换后旧 Token 立即失效。
    fn generates_persists_and_rotates_token() {
        let dir = TempDir::new();
        let store = McpTokenStore::open(dir.path()).unwrap();
        let first = store.current().unwrap();
        assert!(first.starts_with(TOKEN_PREFIX));
        assert_eq!(first.len(), TOKEN_PREFIX.len() + TOKEN_BYTES * 2);
        assert!(store.verify_header(Some(&format!("Bearer {}", first.as_str()))));
        assert!(store.verify_header(Some(&format!("bearer {}", first.as_str()))));
        assert!(!store.verify_header(Some("Bearer wrong")));
        assert!(!store.verify_header(None));

        let reopened = McpTokenStore::open(dir.path()).unwrap();
        assert_eq!(reopened.current().unwrap().as_str(), first.as_str());

        store.regenerate().unwrap();
        let second = store.current().unwrap();
        assert_ne!(second.as_str(), first.as_str());
        assert!(!store.verify_header(Some(&format!("Bearer {}", first.as_str()))));
        assert!(store.verify_header(Some(&format!("Bearer {}", second.as_str()))));
    }

    #[test]
    /// Host 与 Origin 防护阻止非本机域名与子域名冒充。
    fn validates_loopback_host_and_origin() {
        assert!(is_valid_host(Some("127.0.0.1:27182"), 27182));
        assert!(is_valid_host(Some("localhost:27182"), 27182));
        assert!(is_valid_host(Some("[::1]:27182"), 27182));
        assert!(!is_valid_host(None, 27182));
        assert!(!is_valid_host(Some("evil.com:27182"), 27182));
        assert!(!is_valid_host(Some("127.0.0.1:9999"), 27182));

        assert!(is_valid_origin(None));
        assert!(is_valid_origin(Some("http://127.0.0.1:1420")));
        assert!(is_valid_origin(Some("http://localhost:3000")));
        assert!(is_valid_origin(Some("http://[::1]:5173")));
        assert!(!is_valid_origin(Some("https://evil.com")));
        assert!(!is_valid_origin(Some("http://localhost.evil.com")));
        assert!(!is_valid_origin(Some("http://127.0.0.1@evil.com")));
        assert!(!is_valid_origin(Some("http://localhost:3000/path")));
    }
}
