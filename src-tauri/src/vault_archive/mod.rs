//! Vault 归档（导出 / 导入）的格式、校验与事务切换。
//!
//! 本模块只处理 Vault 根内的文件，不接触应用配置目录；所有错误只暴露安全
//! 文案，原始 zip / 文件系统细节写后端日志。导入必须先完整校验再写 staging，
//! 当前 Vault 只会在共享的切换流程中被整体替换。

pub(crate) mod entry;
pub(crate) mod export;
pub(crate) mod import;
pub(crate) mod manifest;
pub(crate) mod space;
pub(crate) mod switch;

/// 归档清单的结构版本；读取到更高版本时必须熔断。
pub(crate) const FORMAT_VERSION: u64 = 1;

/// 构造归档校验错误的统一入口，避免调用方散落重复的错误码。
pub(crate) fn archive_error(
    code: &'static str,
    message: impl Into<String>,
) -> crate::error::CommandError {
    crate::error::CommandError::new(code, message)
}
