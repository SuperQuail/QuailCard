//! 归档根级清单：识别规范导出，并在结构版本高于当前应用时熔断。

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{archive_error, FORMAT_VERSION};
use crate::error::CommandError;

/// 规范导出在 zip 根级写入的清单文件名；刻意取得足够独特以防和用户文件重名。
pub(crate) const MANIFEST_FILE_NAME: &str = "quailcard-vault-manifest.json";
/// 仅 QuailCard 的 Vault 归档会写这个 kind。
pub(crate) const MANIFEST_KIND: &str = "quailcard-vault-archive";
/// v1 规范布局的 payload 目录名。
pub(crate) const PAYLOAD_ROOT: &str = "vault";

/// 根级 manifest。未知字段忽略、缺失字段按默认值；身份字段另行严格校验。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct VaultArchiveManifest {
    pub format_version: u64,
    pub kind: String,
    pub app_version: String,
    pub created_at_unix: u64,
    pub payload_root: String,
    pub entry_count: u64,
    pub file_count: u64,
    pub total_bytes: u64,
    pub includes_quailcard: bool,
}

impl Default for VaultArchiveManifest {
    /// 缺字段时使用只代表“当前格式空归档”的默认值，避免读到旧数据时 panic。
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            kind: MANIFEST_KIND.to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            created_at_unix: 0,
            payload_root: PAYLOAD_ROOT.to_string(),
            entry_count: 0,
            file_count: 0,
            total_bytes: 0,
            includes_quailcard: false,
        }
    }
}

impl VaultArchiveManifest {
    /// 根据导出计划生成当前版本的完整清单（写完整，供读取端只读容错）。
    pub(crate) fn for_export(
        entry_count: u64,
        file_count: u64,
        total_bytes: u64,
        includes_quailcard: bool,
    ) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            created_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or_default(),
            entry_count,
            file_count,
            total_bytes,
            includes_quailcard,
            ..Self::default()
        }
    }

    /// 序列化为 UTF-8 JSON 字节；清单字段均为无敏感信息的大小/身份信息。
    pub(crate) fn to_json(&self) -> Result<Vec<u8>, CommandError> {
        serde_json::to_vec_pretty(self).map_err(|error| {
            eprintln!("VAULT_ARCHIVE_MANIFEST_SERIALIZE_ERROR(detail): {error}");
            archive_error("VAULT_ARCHIVE_EXPORT_FAILED", "无法生成 Vault 归档清单")
        })
    }
}

/// 解析并校验 manifest：先作版本熔断，再检查身份字段。
///
/// formatVersion 缺失或不是数字时不沿用旧文件的“缺省=当前版本”规则：
/// manifest 是识别布局的判别文件，猜版本会把未知格式当 v1 解压。
pub(crate) fn parse_manifest(bytes: &[u8]) -> Result<VaultArchiveManifest, CommandError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| {
        eprintln!("VAULT_ARCHIVE_MANIFEST_PARSE_ERROR(detail): {error}");
        invalid_manifest()
    })?;
    let Some(version) = value.get("formatVersion").and_then(|value| value.as_u64()) else {
        return Err(invalid_manifest());
    };
    if version > FORMAT_VERSION {
        return Err(archive_error(
            "VAULT_ARCHIVE_FORMAT_NEWER",
            "压缩包由更新版本的 QuailCard 创建，请先升级应用",
        ));
    }
    if version != FORMAT_VERSION {
        return Err(invalid_manifest());
    }
    // kind/payloadRoot 是命令式身份字段，不能被 serde(default) 悄悄补齐。
    if value.get("kind").and_then(|value| value.as_str()) != Some(MANIFEST_KIND)
        || value.get("payloadRoot").and_then(|value| value.as_str()) != Some(PAYLOAD_ROOT)
    {
        return Err(invalid_manifest());
    }
    let manifest: VaultArchiveManifest = serde_json::from_value(value).map_err(|error| {
        eprintln!("VAULT_ARCHIVE_MANIFEST_DESERIALIZE_ERROR(detail): {error}");
        invalid_manifest()
    })?;
    if manifest.kind != MANIFEST_KIND || manifest.payload_root != PAYLOAD_ROOT {
        return Err(invalid_manifest());
    }
    Ok(manifest)
}

/// 所有 manifest 校验失败共用的安全错误。
fn invalid_manifest() -> CommandError {
    archive_error(
        "VAULT_ARCHIVE_MANIFEST_INVALID",
        "压缩包内的 Vault 清单无效",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 当前版本清单可往返解析，未知字段被忽略（前向演化容忍）。
    fn roundtrip_and_unknown_fields_are_ignored() {
        let manifest = VaultArchiveManifest::for_export(3, 2, 100, true);
        let mut value = serde_json::to_value(&manifest).unwrap();
        value["futureField"] = serde_json::json!({ "x": 1 });
        let parsed = parse_manifest(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(parsed, manifest);
    }

    #[test]
    /// 高版本必须熔断，即便其余字段完全合法。
    fn newer_format_is_rejected() {
        let mut value = serde_json::to_value(VaultArchiveManifest::default()).unwrap();
        value["formatVersion"] = serde_json::json!(FORMAT_VERSION + 1);
        let error = parse_manifest(&serde_json::to_vec(&value).unwrap()).unwrap_err();
        assert_eq!(error.code, "VAULT_ARCHIVE_FORMAT_NEWER");
    }

    #[test]
    /// manifest 身份字段缺失、kind 不符或格式版本缺失均拒绝而不是回退旧布局。
    fn invalid_manifest_fields_are_rejected() {
        assert_eq!(
            parse_manifest(br#"{"formatVersion":1}"#).unwrap_err().code,
            "VAULT_ARCHIVE_MANIFEST_INVALID"
        );
        assert_eq!(
            parse_manifest(b"not json").unwrap_err().code,
            "VAULT_ARCHIVE_MANIFEST_INVALID"
        );
        let mut value = serde_json::to_value(VaultArchiveManifest::default()).unwrap();
        value["kind"] = serde_json::json!("something-else");
        assert_eq!(
            parse_manifest(&serde_json::to_vec(&value).unwrap())
                .unwrap_err()
                .code,
            "VAULT_ARCHIVE_MANIFEST_INVALID"
        );
    }
}
