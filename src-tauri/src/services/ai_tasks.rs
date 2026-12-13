use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::AppServices;
use crate::{
    ai::{
        build_evaluation_prompt, build_follow_up_feedback_prompt, build_follow_up_question_prompt,
        debug_stage, evaluation_tool, follow_up_feedback_tool, follow_up_question_tool,
        parse_evaluation_response, parse_follow_up_feedback, parse_follow_up_question,
        validate_follow_up_input, MultiToolRequest, ToolCallBatch, ToolRequest,
    },
    error::CommandError,
    models::{
        AiEvaluationResult, AnsweredReviewInput, EvaluateAnswerInput, InterviewFollowUpInput,
        InterviewFollowUpResult, ProviderConfig, ReviewRating, SubmitReviewInput,
    },
    storage::Storage,
};

impl AppServices {
    /// 独立判定当前回答，并原子写入判定、评分和调度结果。
    pub async fn evaluate_answer(
        &self,
        storage: &Storage,
        input: EvaluateAnswerInput,
    ) -> Result<AiEvaluationResult, CommandError> {
        validate_evaluation_input(&input)?;
        // 先取快照再查重，避免同键并发提交在两次读取之间推进调度而误报冲突。
        let context = storage.get_ai_evaluation_context(&input.card_id).await?;
        if !input.practice {
            if let Some(recorded) = storage
                .get_recorded_ai_evaluation(&input.idempotency_key, &input.card_id)
                .await?
            {
                return restore_recorded_evaluation(storage, &input.card_id, &recorded).await;
            }
        }

        let check_version = |current: &crate::models::AiEvaluationContext| {
            if current.schedule_version != input.expected_version
                || Some(current.card_version) != input.expected_revision
            {
                return Err(CommandError::new(
                    "REVIEW_CONFLICT",
                    "卡片状态已在其他会话更新，请刷新队列",
                ));
            }
            Ok(())
        };
        check_version(&context)?;
        let (system_prompt, user_prompt) = build_evaluation_prompt(&context, &input.user_answer)?;
        let tool = evaluation_tool().definition();
        let config = storage.get_active_provider_config().await?;
        let trace_id = Uuid::now_v7().to_string();
        let arguments = self
            .call_configured_tool(
                storage,
                &config,
                ToolRequest {
                    trace_id: &trace_id,
                    turn: 1,
                    system_prompt: &system_prompt,
                    user_prompt: &user_prompt,
                    images: &[],
                    tool: &tool,
                    timeout: Duration::from_secs(45),
                },
            )
            .await?;
        let evaluation = parse_evaluation_response(arguments)?;
        debug_stage(
            &trace_id,
            format!("evaluation.done: correct={}", evaluation.is_correct),
        );
        if input.practice {
            check_version(&storage.get_ai_evaluation_context(&input.card_id).await?)?;
            return Ok(evaluation);
        }
        let evaluation_json = serde_json::to_string(&evaluation)
            .map_err(|error| CommandError::new("SERIALIZATION_ERROR", error.to_string()))?;
        storage
            .submit_answered_review(
                AnsweredReviewInput {
                    expected_revision: input.expected_revision,
                    review: SubmitReviewInput {
                        card_id: input.card_id.clone(),
                        rating: if evaluation.is_correct {
                            ReviewRating::Good
                        } else {
                            ReviewRating::Again
                        },
                        expected_version: input.expected_version,
                        idempotency_key: input.idempotency_key.clone(),
                    },
                    user_answer: Some(input.user_answer),
                    duration_ms: input.duration_ms,
                },
                Some(&evaluation_json),
            )
            .await?;
        let recorded = storage
            .get_recorded_ai_evaluation(&input.idempotency_key, &input.card_id)
            .await?
            .ok_or_else(|| {
                CommandError::new("DATABASE_DATA_INVALID", "AI 判定记录提交后不可读取")
            })?;
        restore_recorded_evaluation(storage, &input.card_id, &recorded).await
    }

    /// 模拟面试官二层追问或点评追问回答：纯内存对话，绝不写入或改写卡片排期与复习历史。
    pub async fn interview_follow_up(
        &self,
        storage: &Storage,
        input: InterviewFollowUpInput,
    ) -> Result<InterviewFollowUpResult, CommandError> {
        validate_follow_up_input(&input)?;
        let context = storage.get_ai_evaluation_context(&input.card_id).await?;
        let config = storage.get_active_provider_config().await?;
        let trace_id = Uuid::now_v7().to_string();
        if input.follow_up_answer.is_some() {
            let (system_prompt, user_prompt) = build_follow_up_feedback_prompt(&context, &input);
            let tool = follow_up_feedback_tool().definition();
            let arguments = self
                .call_configured_tool(
                    storage,
                    &config,
                    ToolRequest {
                        trace_id: &trace_id,
                        turn: input.history.len() + 1,
                        system_prompt: &system_prompt,
                        user_prompt: &user_prompt,
                        images: &[],
                        tool: &tool,
                        timeout: Duration::from_secs(45),
                    },
                )
                .await?;
            debug_stage(&trace_id, "interview.followup.feedback.done");
            parse_follow_up_feedback(arguments)
        } else {
            let (system_prompt, user_prompt) = build_follow_up_question_prompt(&context, &input);
            let tool = follow_up_question_tool().definition();
            let arguments = self
                .call_configured_tool(
                    storage,
                    &config,
                    ToolRequest {
                        trace_id: &trace_id,
                        turn: input.history.len() + 1,
                        system_prompt: &system_prompt,
                        user_prompt: &user_prompt,
                        images: &[],
                        tool: &tool,
                        timeout: Duration::from_secs(45),
                    },
                )
                .await?;
            debug_stage(&trace_id, "interview.followup.question.done");
            parse_follow_up_question(arguments)
        }
    }

    /// 按供应商认证类型选择 API Key 或 ChatGPT OAuth 工具调用。
    async fn call_configured_tool(
        &self,
        storage: &Storage,
        config: &ProviderConfig,
        request: ToolRequest<'_>,
    ) -> Result<Value, CommandError> {
        match config.auth_type.as_deref() {
            Some("openai_oauth") => {
                let access = self.load_openai_access(storage, config).await?;
                self.ai
                    .call_openai_oauth_tool(
                        config,
                        &access.access_token,
                        access.account_id.as_deref(),
                        request,
                    )
                    .await
            }
            Some("api_key") => {
                let api_key = Zeroizing::new(self.load_api_key(storage, config).await?);
                self.ai.call_tool(config, &api_key, request).await
            }
            _ => Err(CommandError::new(
                "PROVIDER_CREDENTIAL_MISSING",
                "请先配置 API Key 或登录 ChatGPT",
            )),
        }
    }

    /// 按供应商认证类型分发多工具自主调用请求。
    pub(super) async fn call_configured_multi_tool(
        &self,
        storage: &Storage,
        config: &ProviderConfig,
        request: MultiToolRequest<'_>,
    ) -> Result<ToolCallBatch, CommandError> {
        self.call_configured_multi_tool_streaming(storage, config, request, None)
            .await
    }

    /// 带可见文本增量的多工具调用；delta 只接收正文，不接收思考。
    pub(super) async fn call_configured_multi_tool_streaming<'a>(
        &'a self,
        storage: &'a Storage,
        config: &'a ProviderConfig,
        request: MultiToolRequest<'a>,
        delta: Option<&'a (dyn Fn(&str) + Send + Sync)>,
    ) -> Result<ToolCallBatch, CommandError> {
        match config.auth_type.as_deref() {
            Some("openai_oauth") => {
                let access = self.load_openai_access(storage, config).await?;
                self.ai
                    .call_openai_oauth_multi_tool_with_delta(
                        config,
                        &access.access_token,
                        access.account_id.as_deref(),
                        request,
                        delta,
                    )
                    .await
            }
            Some("api_key") => {
                let api_key = Zeroizing::new(self.load_api_key(storage, config).await?);
                self.ai
                    .call_multi_tool_with_delta(config, &api_key, request, delta)
                    .await
            }
            _ => Err(CommandError::new(
                "PROVIDER_CREDENTIAL_MISSING",
                "请先配置 API Key 或登录 ChatGPT",
            )),
        }
    }
}

/// 校验 AI 判定请求中的卡片、回答和幂等字段。
fn validate_evaluation_input(input: &EvaluateAnswerInput) -> Result<(), CommandError> {
    if input.card_id.trim().is_empty() {
        return Err(CommandError::validation("卡片 ID 无效"));
    }
    if !input.practice
        && (input.idempotency_key.trim().is_empty() || input.idempotency_key.len() > 200)
    {
        return Err(CommandError::validation("卡片 ID 或幂等键无效"));
    }
    if input.user_answer.trim().is_empty() || input.user_answer.chars().count() > 8_000 {
        return Err(CommandError::validation("回答长度必须为 1-8,000 个字符"));
    }
    Ok(())
}

/// 恢复幂等重试对应的历史判定和当前调度状态。
async fn restore_recorded_evaluation(
    storage: &Storage,
    card_id: &str,
    evaluation_json: &str,
) -> Result<AiEvaluationResult, CommandError> {
    let mut evaluation: AiEvaluationResult = serde_json::from_str(evaluation_json)
        .map_err(|_| CommandError::new("DATABASE_DATA_INVALID", "已保存的 AI 判定格式无效"))?;
    evaluation.progress = Some(storage.get_review_progress(card_id).await?);
    Ok(evaluation)
}
