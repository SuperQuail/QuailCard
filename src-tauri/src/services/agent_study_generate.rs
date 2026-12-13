//! 仅编排本次学习快照，调用前后均由宿主校验取消、授权和快照版本。
#[path = "agent_study_batch.rs"]
mod batch;
#[path = "agent_study_merge.rs"]
mod merge;
#[path = "agent_study_prompt.rs"]
mod prompt;
#[cfg(test)]
#[path = "agent_study_generate_tests.rs"]
mod tests;

use crate::{
    error::CommandError,
    services::{agent::estimate_text_tokens as estimate, agent_ports::AgentModel},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Cache {
    pub snapshot: [u8; 32],
    pub requests: HashMap<[u8; 32], Result<String, &'static str>>,
}

pub(super) struct Event {
    pub stage: &'static str,
    pub completed: usize,
    pub total: usize,
    pub estimated_input: u64,
    pub call: Option<Call>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Call {
    pub stage: &'static str,
    pub batch: usize,
    pub attempt: usize,
    pub system: String,
    pub input: String,
    pub output: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

type Reporter<'a> = dyn Fn(Event) -> Result<(), CommandError> + Sync + Send + 'a;

struct Session<'a> {
    model: &'a dyn AgentModel,
    cache: &'a mut Cache,
    report: &'a Reporter<'a>,
    available: u64,
}

struct Phase {
    stage: &'static str,
    system: String,
    overhead: u64,
    budget: u64,
    completed: usize,
    total: usize,
}

enum Outcome {
    Note(String),
    Split(CommandError),
}

/// 以长度分隔各字段，避免不同记录边界或不同模型共享结果。
fn fingerprint<'a>(parts: impl IntoIterator<Item = &'a str>) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.len().to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize().into()
}

/// 只有明确的窗口或输出截断错误才拆分，普通参数拒绝不可重放。
fn needs_split(code: &str) -> bool {
    matches!(
        code,
        "CONTEXT_WINDOW_EXCEEDED"
            | "PROVIDER_CONTEXT_WINDOW_EXCEEDED"
            | "AGENT_STUDY_TRUNCATED"
            | "AGENT_INCOMPLETE_RESPONSE"
    )
}

/// 只重试瞬时请求错误，鉴权、配额、取消和无效输出原样停止。
fn transient(code: &str) -> bool {
    matches!(
        code,
        "PROVIDER_TIMEOUT"
            | "PROVIDER_UNREACHABLE"
            | "PROVIDER_RESPONSE_INCOMPLETE"
            | "RESPONSE_INCOMPLETE"
            | "PROVIDER_REQUEST_FAILED"
            | "PROVIDER_RATE_LIMITED"
            | "PROVIDER_OVERLOADED"
            | "PROVIDER_SERVER_ERROR"
            | "TIMEOUT"
            | "TRANSPORT"
            | "RATE_LIMIT"
            | "OVERLOADED"
            | "SERVER"
            | "NETWORK_ERROR"
    )
}

/// 合并已有正文时空内容标记也属于无效输出，禁止据此清空章节。
fn validate(text: &str, tools: bool, merging: bool) -> Result<String, CommandError> {
    let text = text.trim();
    let valid = text
        .strip_prefix("# ")
        .and_then(|s| s.split_once('\n'))
        .is_some_and(|(heading, body)| {
            !heading.trim_matches([' ', '\r', '\t', '#']).is_empty()
                && body.lines().any(|line| {
                    let line = line.trim();
                    !line.starts_with('#') && line.chars().any(char::is_alphanumeric)
                })
                && !body.lines().any(|line| line.trim() == "NO_STUDY")
        });
    if tools || text.contains('\0') || !(valid || (!merging && text == "NO_STUDY")) {
        return Err(CommandError::new(
            "AGENT_INVALID_REPLY",
            "模型未返回完整学习笔记，请重试",
        ));
    }
    Ok(text.to_owned())
}

impl Phase {
    /// 预留消息角色、协议包装和系统提示词，数组与转义由分批器另计。
    fn new(available: u64, merging: bool) -> Self {
        let system = prompt::system(merging, available);
        let overhead = estimate(&system) + 32;
        Self {
            stage: if merging { "merging" } else { "generating" },
            system,
            overhead,
            budget: available.saturating_sub(overhead),
            completed: 0,
            total: 0,
        }
    }

    /// 失败调用不增加完成数，后续拆分只扩展当前阶段的总数。
    fn event(&self, estimated_input: u64, call: Option<Call>) -> Event {
        Event {
            stage: self.stage,
            completed: self.completed,
            total: self.total,
            estimated_input,
            call,
        }
    }
}

impl Session<'_> {
    /// 报告错误直接向上传递，绝不交给模型错误的重试或拆分逻辑。
    async fn request(&mut self, phase: &mut Phase, input: String) -> Result<Outcome, CommandError> {
        let cost = estimate(&input);
        if cost > phase.budget {
            return Ok(Outcome::Split(batch::too_small()));
        }
        let estimated = phase.overhead + cost;
        let key = fingerprint([phase.system.as_str(), input.as_str()]);
        if let Some(saved) = self.cache.requests.get(&key) {
            let result = match saved {
                Ok(text) => {
                    phase.completed += 1;
                    Outcome::Note(text.clone())
                }
                Err(code) => Outcome::Split(CommandError::new(code, "模型无法完整处理此学习片段")),
            };
            (self.report)(phase.event(estimated, None))?;
            return Ok(result);
        }
        let messages = [json!({"role":"user", "content":input})];
        let mut attempt = 1;
        loop {
            let mut event = phase.event(estimated, None);
            if attempt > 1 {
                event.stage = "retrying";
            }
            (self.report)(event)?;
            let started = Instant::now();
            let response = self
                .model
                .call_metered(&phase.system, &messages, &[], &|_| {}, &|_| {}, "")
                .await;
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let (result, output, usage) = match response {
                Ok((reply, usage)) => (
                    validate(
                        &reply.text,
                        !reply.calls.is_empty(),
                        phase.stage == "merging",
                    ),
                    reply.text,
                    usage,
                ),
                Err(error) => (Err(error), String::new(), None),
            };
            let call = Call {
                stage: phase.stage,
                batch: phase.completed + 1,
                attempt,
                system: phase.system.clone(),
                input: input.clone(),
                output,
                input_tokens: usage.as_ref().map(|u| u.input_tokens),
                output_tokens: usage.as_ref().map(|u| u.output_tokens),
                cache_read_tokens: usage.and_then(|u| u.cache_read_tokens),
                elapsed_ms,
                error: result
                    .as_ref()
                    .err()
                    .map(|e| format!("{}（{}）", e.message, e.code)),
            };
            if result.is_ok() {
                phase.completed += 1;
            }
            (self.report)(phase.event(estimated, Some(call)))?;
            match result {
                Ok(text) => {
                    // 空标记只有整份快照都无内容才成立，混合结果重试时必须重新判定。
                    if text != "NO_STUDY" {
                        self.cache.requests.insert(key, Ok(text.clone()));
                    }
                    return Ok(Outcome::Note(text));
                }
                Err(error) if needs_split(error.code) => {
                    self.cache.requests.insert(key, Err(error.code));
                    return Ok(Outcome::Split(error));
                }
                Err(error) if transient(error.code) && attempt < 3 => {
                    let wait = error.retry_after_ms.unwrap_or(250 * attempt as u64);
                    if wait > 5000 {
                        return Err(error);
                    }
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

/// 只复用相同模型和有序快照的请求。全部生成成功后才允许进入合并阶段。
pub(super) async fn run(
    model: &dyn AgentModel,
    records: &[String],
    cache: &mut Cache,
    report: &(dyn Fn(Event) -> Result<(), CommandError> + Sync + Send),
) -> Result<String, CommandError> {
    let usage = model.context_usage();
    let window = usage.context_window.filter(|v| *v > 0);
    let limit = window.unwrap_or(8192);
    let reserve = match (window, usage.reserved_output_tokens) {
        (_, 0) => limit / 4,
        (None, n) => n.min(limit / 2),
        (_, n) => n,
    };
    let available = limit.saturating_sub(reserve).saturating_sub(limit / 10);
    let config = format!("{window:?}/{}", usage.reserved_output_tokens);
    let snapshot = fingerprint(
        [
            usage.provider_id.as_str(),
            usage.model.as_str(),
            config.as_str(),
        ]
        .into_iter()
        .chain(records.iter().map(String::as_str)),
    );
    if cache.snapshot != snapshot {
        cache.requests.clear();
        cache.snapshot = snapshot;
    }
    if records.is_empty() {
        return Err(super::service::empty());
    }
    let mut phase = Phase::new(available, false);
    if phase.budget < 40 {
        return Err(batch::too_small());
    }
    let mut queue = batch::plan(records, phase.budget)?;
    phase.total = queue.len();
    report(Event {
        stage: "planning",
        completed: 0,
        total: phase.total,
        estimated_input: records.iter().map(|s| estimate(s) + 1).sum::<u64>()
            + (phase.overhead + 2) * phase.total as u64,
        call: None,
    })?;
    let mut session = Session {
        model,
        cache,
        report,
        available,
    };
    let mut notes = Vec::new();
    let mut empty_batches = 0;
    while let Some(item) = queue.pop_front() {
        match session.request(&mut phase, item.input()).await? {
            Outcome::Note(note) if note == "NO_STUDY" => {
                empty_batches += 1;
            }
            Outcome::Note(note) => notes.push(note),
            Outcome::Split(error) => {
                let (left, right) = item.split(phase.budget).ok_or(error)?;
                queue.push_front(right);
                queue.push_front(left);
                phase.total += 1;
            }
        }
    }
    if notes.is_empty() {
        return Err(super::service::empty());
    }
    if empty_batches > 0 {
        return Err(CommandError::new(
            "AGENT_INVALID_REPLY",
            "部分学习片段未生成正文，请重试",
        ));
    }
    merge::combine(&mut session, notes).await
}
