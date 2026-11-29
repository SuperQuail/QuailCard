//! 模拟面试追问引擎：基于当前题干、参考答案、用户回答与遗漏点生成二层追问与轻量点评。
//!
//! 契约：仅生成内存级对话反馈，绝不修改卡片存储、复习历史或 FSRS 排期；
//! 与 evaluation.rs 保持一致，强制走严格 JSON Schema 工具调用，禁止自由文本漂移。

use serde::Deserialize;
use serde_json::{json, Value};

use super::tools::spec::{ToolEffect, ToolSpec};
use crate::{
    error::CommandError,
    models::{AiEvaluationContext, InterviewFollowUpInput, InterviewFollowUpResult},
};

/// 单张卡片允许的最多面试官追问轮次，防止复习节奏被无限对话拖垮。
pub const MAX_FOLLOW_UP_TURNS: usize = 2;

#[derive(Deserialize)]
struct RawFollowUpQuestion {
    schema_version: u32,
    follow_up_question: String,
    focus_point: String,
}

#[derive(Deserialize)]
struct RawFollowUpFeedback {
    schema_version: u32,
    is_solid: bool,
    feedback: String,
    suggested_answer: String,
}

/// 校验追问请求参数边界。
pub fn validate_follow_up_input(input: &InterviewFollowUpInput) -> Result<(), CommandError> {
    if input.card_id.trim().is_empty() {
        return Err(CommandError::validation("卡片 ID 无效"));
    }
    if input.initial_answer.trim().is_empty() || input.initial_answer.chars().count() > 8_000 {
        return Err(CommandError::validation(
            "初始回答长度必须为 1-8,000 个字符",
        ));
    }
    if input.history.len() >= MAX_FOLLOW_UP_TURNS && input.follow_up_answer.is_none() {
        return Err(CommandError::validation("单题最多追问两轮，建议进入下一题"));
    }
    if input.history.len() > MAX_FOLLOW_UP_TURNS {
        return Err(CommandError::validation("追问轮次超出上限"));
    }
    if let Some(answer) = input.follow_up_answer.as_deref() {
        if answer.trim().is_empty() || answer.chars().count() > 4_000 {
            return Err(CommandError::validation(
                "追问回答长度必须为 1-4,000 个字符",
            ));
        }
        let question = input
            .current_follow_up_question
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        if question.is_empty() || question.chars().count() > 1_000 {
            return Err(CommandError::validation("当前追问问题不能为空"));
        }
    }
    Ok(())
}

/// 构造生成下一道「面试官追问」的系统与用户提示词。
pub fn build_follow_up_question_prompt(
    context: &AiEvaluationContext,
    input: &InterviewFollowUpInput,
) -> (String, String) {
    let payload = json!({
        "card_question": context.question,
        "reference_answer": context.reference_answer,
        "rubric_points": context.rubric_points,
        "candidate_initial_answer": input.initial_answer,
        "missing_points": input.missing_points,
        "previous_follow_ups": input.history.iter().map(|turn| json!({
            "question": turn.question,
            "answer": turn.user_answer,
            "feedback": turn.feedback,
        })).collect::<Vec<_>>(),
    });
    let system = "你是一位专业、犀利但有建设性的技术面试官。根据候选人刚才对考题的作答、遗漏要点以及既有追问历史，提出 1 个直击底层原理、边界条件或实战取舍的二层追问。要求：问题聚焦具体、不超过 120 字、绝不与原题或历史追问重复。必须调用 submit_follow_up_question 工具提交，禁止输出普通文本。".to_string();
    (system, payload.to_string())
}

/// 构造点评候选人「追问作答」的系统与用户提示词。
pub fn build_follow_up_feedback_prompt(
    context: &AiEvaluationContext,
    input: &InterviewFollowUpInput,
) -> (String, String) {
    let payload = json!({
        "card_question": context.question,
        "reference_answer": context.reference_answer,
        "follow_up_question": input.current_follow_up_question.as_deref().unwrap_or_default(),
        "candidate_follow_up_answer": input.follow_up_answer.as_deref().unwrap_or_default(),
        "previous_follow_ups": input.history.iter().map(|turn| json!({
            "question": turn.question,
            "answer": turn.user_answer,
            "feedback": turn.feedback,
        })).collect::<Vec<_>>(),
    });
    let system = "你是一位专业技术面试官。针对候选人对追问的回答，给出简明点评与精炼的标准回答要点（支持 Markdown 和行内代码）。只评判知识准确性与深度，不因口语化扣分。必须调用 submit_follow_up_feedback 工具提交，禁止输出普通文本。".to_string();
    (system, payload.to_string())
}

/// 生成追问问题的严格工具 Schema。
pub fn follow_up_question_tool() -> ToolSpec {
    ToolSpec {
        name: "submit_follow_up_question",
        description: "提交一道针对性的面试官二层追问与考察维度标签",
        schema: json!({
            "type": "object",
            "properties": {
                "schema_version": { "type": "integer", "enum": [1] },
                "follow_up_question": { "type": "string" },
                "focus_point": { "type": "string" }
            },
            "required": ["schema_version", "follow_up_question", "focus_point"],
            "additionalProperties": false
        }),
        effect: ToolEffect::Read,
    }
}

/// 点评追问回答的严格工具 Schema。
pub fn follow_up_feedback_tool() -> ToolSpec {
    ToolSpec {
        name: "submit_follow_up_feedback",
        description: "提交对候选人追问作答的点评与参考要点",
        schema: json!({
            "type": "object",
            "properties": {
                "schema_version": { "type": "integer", "enum": [1] },
                "is_solid": { "type": "boolean" },
                "feedback": { "type": "string" },
                "suggested_answer": { "type": "string" }
            },
            "required": ["schema_version", "is_solid", "feedback", "suggested_answer"],
            "additionalProperties": false
        }),
        effect: ToolEffect::Read,
    }
}

/// 解析面试官生成的追问问题。
pub fn parse_follow_up_question(arguments: Value) -> Result<InterviewFollowUpResult, CommandError> {
    let raw: RawFollowUpQuestion = serde_json::from_value(arguments).map_err(|_| {
        CommandError::provider(
            "PROVIDER_TOOL_RESPONSE_INVALID",
            "追问工具参数不符合约定结构",
        )
    })?;
    if raw.schema_version != 1 || raw.follow_up_question.trim().is_empty() {
        return Err(CommandError::provider(
            "PROVIDER_RESPONSE_INVALID",
            "模型返回的追问内容不完整",
        ));
    }
    let focus = raw.focus_point.trim();
    Ok(InterviewFollowUpResult {
        mode: "question".to_string(),
        follow_up_question: raw.follow_up_question.trim().to_string(),
        focus_point: if focus.is_empty() {
            "深入追问".to_string()
        } else {
            focus.chars().take(24).collect()
        },
        feedback: String::new(),
        is_solid: None,
        suggested_answer: String::new(),
    })
}

/// 解析面试官对追问回答的点评结果。
pub fn parse_follow_up_feedback(arguments: Value) -> Result<InterviewFollowUpResult, CommandError> {
    let raw: RawFollowUpFeedback = serde_json::from_value(arguments).map_err(|_| {
        CommandError::provider(
            "PROVIDER_TOOL_RESPONSE_INVALID",
            "追问点评参数不符合约定结构",
        )
    })?;
    if raw.schema_version != 1 || raw.feedback.trim().is_empty() {
        return Err(CommandError::provider(
            "PROVIDER_RESPONSE_INVALID",
            "模型返回的追问点评不完整",
        ));
    }
    Ok(InterviewFollowUpResult {
        mode: "feedback".to_string(),
        follow_up_question: String::new(),
        focus_point: String::new(),
        feedback: raw.feedback.trim().to_string(),
        is_solid: Some(raw.is_solid),
        suggested_answer: raw.suggested_answer.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::InterviewFollowUpTurn;

    #[test]
    /// 追问轮次达到上限时拒绝继续生成新追问。
    fn rejects_exceeding_max_follow_up_turns() {
        let turn = InterviewFollowUpTurn {
            question: "Q".into(),
            user_answer: "A".into(),
            feedback: "F".into(),
        };
        let input = InterviewFollowUpInput {
            card_id: "c1".into(),
            initial_answer: "回答".into(),
            missing_points: vec![],
            history: vec![turn.clone(), turn],
            follow_up_answer: None,
            current_follow_up_question: None,
        };
        let err = validate_follow_up_input(&input).expect_err("应拒绝超限追问");
        assert_eq!(err.code, "VALIDATION_ERROR");
    }

    #[test]
    /// 正确解析面试官追问与追问点评载荷。
    fn parses_question_and_feedback_payloads() {
        let q = parse_follow_up_question(json!({
            "schema_version": 1,
            "follow_up_question": "如果 HashMap 在并发扩容时出现死循环，JDK 8 是如何解决的？",
            "focus_point": "并发安全"
        }))
        .expect("解析追问失败");
        assert_eq!(q.mode, "question");
        assert_eq!(q.focus_point, "并发安全");

        let fb = parse_follow_up_feedback(json!({
            "schema_version": 1,
            "is_solid": true,
            "feedback": "尾插法避免链表成环答得很准确。",
            "suggested_answer": "JDK 8 改头插为尾插，且并发场景应使用 ConcurrentHashMap。"
        }))
        .expect("解析追问点评失败");
        assert_eq!(fb.mode, "feedback");
        assert_eq!(fb.is_solid, Some(true));
        assert!(!fb.suggested_answer.is_empty());
    }
}
