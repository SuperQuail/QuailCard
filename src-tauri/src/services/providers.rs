use std::time::Instant;

use reqwest::Url;
use uuid::Uuid;

use super::AppServices;
use crate::{
    ai::{normalize_base_url, ProviderProtocol},
    error::CommandError,
    models::{
        ConnectionTestResult, ProviderConfig, ProviderInput, ProviderSummary,
        DEEPSEEK_ANTHROPIC_ENDPOINT, DEEPSEEK_ENDPOINT, DEEPSEEK_PROVIDER_ID,
        OPENAI_SUBSCRIPTION_ENDPOINT, OPENAI_SUBSCRIPTION_PROVIDER_ID,
        OPENAI_SUBSCRIPTION_PROVIDER_TYPE,
    },
    storage::Storage,
};

impl AppServices {
    /// 保存供应商配置，并在一个 SQLite 事务内切换加密凭据。
    pub async fn save_provider(
        &self,
        storage: &Storage,
        mut input: ProviderInput,
    ) -> Result<ProviderSummary, CommandError> {
        normalize_provider_input(&mut input)?;
        let _guard = self.vault.lock_operations().await;
        self.oauth.ensure_no_pending_attempt().await?;
        let provider_id = input
            .id
            .clone()
            .unwrap_or_else(|| Uuid::now_v7().to_string());
        let current = storage.get_provider_config(&provider_id).await?;
        let new_api_key = take_new_api_key(&mut input)?;
        validate_provider_subtype(
            current.as_ref(),
            &provider_id,
            &input,
            new_api_key.as_deref(),
        )?;
        ensure_safe_secret_reuse(current.as_ref(), &input, new_api_key.as_deref())?;

        let old_secret_ref = current
            .as_ref()
            .and_then(|config| config.secret_ref.clone());
        let Some(api_key) = new_api_key else {
            let auth_type = current
                .as_ref()
                .and_then(|config| config.auth_type.as_deref());
            let oauth_account_id = current
                .as_ref()
                .and_then(|config| config.oauth_account_id.as_deref());
            return storage
                .save_provider_config(
                    &input,
                    &provider_id,
                    old_secret_ref.as_deref(),
                    auth_type,
                    oauth_account_id,
                    None,
                )
                .await;
        };

        let new_secret_ref = Uuid::now_v7().to_string();
        let envelope = self
            .vault
            .prepare_set_credential(
                storage,
                &new_secret_ref,
                &api_key,
                old_secret_ref.as_deref(),
            )
            .await?;
        storage
            .save_provider_config(
                &input,
                &provider_id,
                Some(&new_secret_ref),
                Some("api_key"),
                None,
                Some(&envelope),
            )
            .await
    }

    /// 删除供应商及其加密凭据。
    pub async fn delete_provider(
        &self,
        storage: &Storage,
        provider_id: &str,
    ) -> Result<(), CommandError> {
        if provider_id == DEEPSEEK_PROVIDER_ID {
            return Err(CommandError::validation("内置 DeepSeek 供应商不可删除"));
        }
        let _guard = self.vault.lock_operations().await;
        self.oauth.ensure_no_pending_attempt().await?;
        let current = storage.get_provider_config(provider_id).await?;
        let envelope = match current
            .as_ref()
            .and_then(|config| config.secret_ref.as_deref())
        {
            Some(secret_ref) => Some(
                self.vault
                    .prepare_delete_credential(storage, secret_ref)
                    .await?,
            ),
            None => None,
        };
        storage
            .delete_provider(provider_id, envelope.as_ref())
            .await
    }

    /// 使用当前表单配置发起真实连接测试，且绝不回传密钥。
    pub async fn test_provider(
        &self,
        storage: &Storage,
        mut input: ProviderInput,
    ) -> Result<ConnectionTestResult, CommandError> {
        normalize_provider_input(&mut input)?;
        let current = match input.id.as_deref() {
            Some(provider_id) => storage.get_provider_config(provider_id).await?,
            None => None,
        };
        let supplied_key = take_new_api_key(&mut input)?;
        if let Some(provider_id) = input.id.as_deref() {
            validate_provider_subtype(
                current.as_ref(),
                provider_id,
                &input,
                supplied_key.as_deref(),
            )?;
        }
        ensure_safe_secret_reuse(current.as_ref(), &input, supplied_key.as_deref())?;
        let config = provider_config_from_input(&input, current.as_ref());

        let started_at = Instant::now();
        match supplied_key.as_deref() {
            Some(api_key) => self.ai.test_connection(&config, api_key).await?,
            None => {
                let stored = current.as_ref().ok_or_else(missing_credential)?;
                match stored.auth_type.as_deref() {
                    Some("openai_oauth") => {
                        let access = self.load_openai_access(storage, stored).await?;
                        self.ai
                            .test_openai_oauth_connection(
                                &config,
                                &access.access_token,
                                access.account_id.as_deref(),
                            )
                            .await?;
                    }
                    Some("api_key") => {
                        let api_key = self.load_api_key(storage, stored).await?;
                        self.ai.test_connection(&config, &api_key).await?;
                    }
                    _ => return Err(missing_credential()),
                }
            }
        }
        let persisted_match = supplied_key.is_none()
            && current
                .as_ref()
                .is_some_and(|stored| same_model_config(stored, &config));
        let provider = if persisted_match {
            storage.set_provider_connected(&config.id).await.ok()
        } else {
            None
        };
        Ok(ConnectionTestResult {
            latency_ms: started_at.elapsed().as_millis().min(u64::MAX as u128) as u64,
            provider,
        })
    }
}

/// 规范化供应商文本字段、协议和 BaseURL。
fn normalize_provider_input(input: &mut ProviderInput) -> Result<(), CommandError> {
    ProviderProtocol::parse(input.protocol.trim())?;
    input.name = input.name.trim().to_string();
    input.short_code = input.short_code.trim().to_string();
    input.protocol = input.protocol.trim().to_string();
    input.model = input.model.trim().to_string();
    input.base_url = normalize_base_url(&input.base_url)?;
    if input.name.is_empty() || input.short_code.is_empty() || input.model.is_empty() {
        return Err(CommandError::validation("供应商名称、简称和模型不能为空"));
    }
    Ok(())
}

/// 取出本次新密钥，并限制异常大的敏感输入。
fn take_new_api_key(input: &mut ProviderInput) -> Result<Option<String>, CommandError> {
    let api_key = input
        .api_key
        .take()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if api_key.as_ref().is_some_and(|value| value.len() > 16_384) {
        return Err(CommandError::validation("API Key 长度超过限制"));
    }
    Ok(api_key)
}

/// 限制内置受保护供应商的协议与固定端点。
fn validate_provider_subtype(
    current: Option<&ProviderConfig>,
    provider_id: &str,
    input: &ProviderInput,
    new_api_key: Option<&str>,
) -> Result<(), CommandError> {
    if provider_id == DEEPSEEK_PROVIDER_ID {
        let expected = if input.protocol == "Anthropic Messages" {
            DEEPSEEK_ANTHROPIC_ENDPOINT
        } else {
            DEEPSEEK_ENDPOINT
        };
        if input.base_url.trim_end_matches('/') != expected {
            return Err(CommandError::validation(
                "内置 DeepSeek 供应商的 API 地址固定为官方端点，不可修改",
            ));
        }
        return Ok(());
    }
    let is_subscription = provider_id == OPENAI_SUBSCRIPTION_PROVIDER_ID
        || current.is_some_and(|config| config.provider_type == OPENAI_SUBSCRIPTION_PROVIDER_TYPE);
    if !is_subscription {
        return Ok(());
    }
    if new_api_key.is_some() {
        return Err(CommandError::validation(
            "OpenAI 订阅供应商只能使用 ChatGPT 登录，不能保存 API Key",
        ));
    }
    if input.protocol != "OpenAI Compatible"
        || input.base_url.trim_end_matches('/') != OPENAI_SUBSCRIPTION_ENDPOINT
    {
        return Err(CommandError::validation(
            "OpenAI 订阅供应商必须使用固定 Codex Responses 端点",
        ));
    }
    Ok(())
}

/// 防止旧密钥被协议变更或跨来源地址复用。
fn ensure_safe_secret_reuse(
    current: Option<&ProviderConfig>,
    input: &ProviderInput,
    new_api_key: Option<&str>,
) -> Result<(), CommandError> {
    let Some(current) = current.filter(|config| config.secret_ref.is_some()) else {
        return Ok(());
    };
    if new_api_key.is_none()
        && (current.protocol != input.protocol || !same_origin(&current.base_url, &input.base_url)?)
    {
        return Err(CommandError::validation(
            "修改协议或 BaseURL 来源时必须输入新 API Key，或重新登录 ChatGPT",
        ));
    }
    Ok(())
}

/// 比较两个供应商地址是否属于同一网络来源。
fn same_origin(left: &str, right: &str) -> Result<bool, CommandError> {
    let left = Url::parse(left).map_err(|_| CommandError::validation("原供应商地址无效"))?;
    let right = Url::parse(right).map_err(|_| CommandError::validation("新供应商地址无效"))?;
    Ok(left.origin().ascii_serialization() == right.origin().ascii_serialization())
}

/// 从前端表单和已保存摘要构造不含密钥的模型配置。
fn provider_config_from_input(
    input: &ProviderInput,
    current: Option<&ProviderConfig>,
) -> ProviderConfig {
    ProviderConfig {
        id: input.id.clone().unwrap_or_else(|| "unsaved".to_string()),
        protocol: input.protocol.clone(),
        model: input.model.clone(),
        base_url: input.base_url.clone(),
        secret_ref: None,
        auth_type: None,
        oauth_account_id: None,
        provider_type: current
            .map(|config| config.provider_type.clone())
            .unwrap_or_else(|| "api".to_string()),
        supports_vision: input.supports_vision,
        // 连接测试沿用表单里的目录，保证测试用的输出上限与保存后一致。
        models: input.models.clone(),
    }
}

/// 判断连接测试是否完全对应已保存配置。
fn same_model_config(left: &ProviderConfig, right: &ProviderConfig) -> bool {
    left.id == right.id
        && left.protocol == right.protocol
        && left.model == right.model
        && left.base_url == right.base_url
        && left.supports_vision == right.supports_vision
}

/// 创建未提供可用密钥的错误。
fn missing_credential() -> CommandError {
    CommandError::new(
        "PROVIDER_CREDENTIAL_MISSING",
        "请先输入或保存 API Key，或登录 ChatGPT",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 创建供应商安全规则测试使用的输入。
    fn test_input(base_url: &str) -> ProviderInput {
        ProviderInput {
            id: Some("provider".to_string()),
            name: "Provider".to_string(),
            short_code: "PR".to_string(),
            protocol: "OpenAI Compatible".to_string(),
            model: "model".to_string(),
            base_url: base_url.to_string(),
            supports_vision: false,
            api_key: None,
            models: Vec::new(),
        }
    }

    #[test]
    /// 更换网络来源时不能静默复用旧密钥。
    fn requires_key_for_origin_change() {
        let current = ProviderConfig {
            id: "provider".to_string(),
            protocol: "OpenAI Compatible".to_string(),
            model: "model".to_string(),
            base_url: "https://old.example/v1/".to_string(),
            secret_ref: Some("ref".to_string()),
            auth_type: Some("api_key".to_string()),
            oauth_account_id: None,
            provider_type: "api".to_string(),
            supports_vision: false,
            models: Vec::new(),
        };
        assert!(ensure_safe_secret_reuse(
            Some(&current),
            &test_input("https://new.example/v1/"),
            None
        )
        .is_err());
    }

    #[test]
    /// 订阅供应商允许自定义模型 ID 和图片能力标记。
    fn subscription_accepts_custom_model_and_vision() {
        let mut input = test_input(OPENAI_SUBSCRIPTION_ENDPOINT);
        input.id = Some(OPENAI_SUBSCRIPTION_PROVIDER_ID.to_string());
        input.model = "gpt-5.6-sol-high".to_string();
        input.supports_vision = true;
        assert!(
            validate_provider_subtype(None, OPENAI_SUBSCRIPTION_PROVIDER_ID, &input, None).is_ok()
        );
    }

    #[tokio::test]
    /// 加密保险库可以保存超过 Windows 单条凭据限制的供应商值。
    async fn stores_large_credential_in_encrypted_vault() {
        let (storage, _config, _vault) = crate::storage::testutil::test_storage().await;
        let services = AppServices::new().expect("创建应用服务失败");
        services
            .initialize(&storage)
            .await
            .expect("初始化保险库失败");
        let credential = format!("sk-{}", "x".repeat(5_000));
        let mut input = test_input("https://example.com/v1");
        input.api_key = Some(credential.clone());
        let provider = services
            .save_provider(&storage, input)
            .await
            .expect("保存大凭据失败");
        let config = storage
            .get_provider_config(&provider.id)
            .await
            .expect("查询供应商配置失败")
            .expect("供应商配置不存在");
        assert_eq!(
            services
                .load_api_key(&storage, &config)
                .await
                .expect("读取大凭据失败"),
            credential
        );
    }

    #[tokio::test]
    /// 内置 DeepSeek 供应商默认存在、不可删除且不可修改 BaseURL。
    async fn protects_builtin_deepseek_provider() {
        let (storage, _config, _vault) = crate::storage::testutil::test_storage().await;
        let services = AppServices::new().expect("创建应用服务失败");
        services
            .initialize(&storage)
            .await
            .expect("初始化保险库失败");

        let ds = storage
            .get_provider_config(DEEPSEEK_PROVIDER_ID)
            .await
            .unwrap()
            .expect("默认应存在内置 DeepSeek 供应商");
        assert_eq!(ds.base_url, DEEPSEEK_ENDPOINT);

        let delete_err = services
            .delete_provider(&storage, DEEPSEEK_PROVIDER_ID)
            .await
            .expect_err("内置 DeepSeek 不应被删除");
        assert_eq!(delete_err.code, "VALIDATION_ERROR");

        let mut bad_url = test_input("https://evil.example.com/v1");
        bad_url.id = Some(DEEPSEEK_PROVIDER_ID.to_string());
        let save_err = services
            .save_provider(&storage, bad_url)
            .await
            .expect_err("内置 DeepSeek 不应允许修改 BaseURL");
        assert_eq!(save_err.code, "VALIDATION_ERROR");

        let mut valid = test_input(DEEPSEEK_ENDPOINT);
        valid.id = Some(DEEPSEEK_PROVIDER_ID.to_string());
        valid.name = "DeepSeek".to_string();
        valid.model = "deepseek-v4-pro".to_string();
        valid.api_key = Some("sk-deepseek-test".to_string());
        let saved = services
            .save_provider(&storage, valid)
            .await
            .expect("允许更新内置 DeepSeek 的密钥与模型");
        assert_eq!(saved.base_url.trim_end_matches('/'), DEEPSEEK_ENDPOINT);
        assert!(saved.has_api_key);
    }
}
