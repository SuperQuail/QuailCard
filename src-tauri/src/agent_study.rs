//! 学习整理独立于聊天。运行、暂存的失败批次、待保存草稿分别管理，模型等待期间不持有文件锁。
#[cfg(test)]
#[path = "agent_study_flow_tests.rs"]
mod flow_tests;
#[path = "services/agent_study_generate.rs"]
mod generate;
#[path = "services/agent_study_material.rs"]
mod material;
#[path = "services/agent_study.rs"]
mod service;
#[path = "agent_study_snapshot.rs"]
mod snapshot;
#[cfg(test)]
#[path = "agent_study_tests.rs"]
mod tests;
use crate::{
    agent_bridge,
    agent_models::AgentChange,
    agent_public_history::study_display_text,
    error::CommandError,
    services::agent_ports::AgentModel,
    storage::{
        agent::{
            study::{conflict, Update},
            AgentFiles,
        },
        now_timestamp, Storage,
    },
    vaultfs::VaultState,
};
use serde::Serialize;
use snapshot::{Check, Snapshot};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Serialize)]
pub struct StudyDraft {
    pub id: String,
    pub path: String,
    pub unchanged: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    request_id: &'a str,
    session_id: &'a str,
    stage: &'static str,
    completed: usize,
    total: usize,
    estimated_input: u64,
    dialogues: usize,
    reviews: usize,
    words: usize,
    model: &'a str,
    call: Option<generate::Call>,
}

pub(crate) struct Start<'a> {
    pub owner: &'a str,
    pub session: &'a str,
    pub provider: &'a str,
    pub paths: Vec<String>,
    pub request_id: Option<String>,
    pub tz_offset_minutes: i32,
    pub recreate: bool,
}

struct Draft {
    update: Update,
    check: Check,
}

enum Stage {
    Running,
    Retry(Box<Snapshot>),
    Ready(Box<Draft>),
    Saving,
}

struct Pending {
    id: String,
    owner: String,
    session: String,
    provider: String,
    root: PathBuf,
    created: Instant,
    token: Uuid,
    cancel: oneshot::Sender<()>,
    stage: Stage,
}
static REQUESTS: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// 十分钟仅用于回收闲置结果；运行和提交不受任务总时长限制。
fn requests() -> Result<std::sync::MutexGuard<'static, Vec<Pending>>, CommandError> {
    let mut pending = REQUESTS
        .lock()
        .map_err(|_| CommandError::new("INTERNAL_ERROR", "笔记草稿暂时不可用"))?;
    pending.retain(|p| {
        matches!(p.stage, Stage::Running | Stage::Saving)
            || p.created.elapsed() < Duration::from_secs(600)
    });
    Ok(pending)
}

/// 与聊天请求使用不同的对话身份，不传入历史消息、工具或推理回调。
pub(crate) async fn translate(
    app: &AppHandle,
    provider: &str,
    text: &str,
) -> Result<String, CommandError> {
    if text.trim().is_empty() || text.chars().count() > 16000 {
        return Err(CommandError::validation("请选择 1 至 16000 字进行翻译"));
    }
    let (model, _) = agent_bridge::model(app, provider, &Uuid::now_v7().to_string()).await?;
    service::request(&model, service::TRANSLATE, text).await
}

/// 获取规范根路径以检测等待模型期间的知识库切换。
fn root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    app.state::<VaultState>()
        .root()?
        .ok_or_else(|| CommandError::new("VAULT_NOT_OPEN", "请先打开知识库"))
}

/// 不存在、过期、已取消、窗口错误共用错误，避免泄露其他窗口的请求状态。
fn expired() -> CommandError {
    CommandError::new("AGENT_STUDY_CANCELLED", "笔记生成已取消或草稿已过期")
}

/// 不管是异步任务被中断、提前返回还是正常结束，都不能留下永久运行的占位。
struct Lease(Uuid);
impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut pending) = REQUESTS.lock() {
            pending.retain(|p| {
                p.token != self.0 || !matches!(p.stage, Stage::Running | Stage::Saving)
            });
        }
    }
}

impl Lease {
    /// 只允许当前这一次运行发布结果；重复 ID 的迟到回包不能写入下一代任务。
    fn park(&self, stage: Stage) -> Result<(), CommandError> {
        let mut pending = requests()?;
        let entry = pending
            .iter_mut()
            .find(|p| p.token == self.0)
            .ok_or_else(expired)?;
        entry.stage = stage;
        entry.created = Instant::now();
        Ok(())
    }
}

struct Run {
    lease: Lease,
    stop: oneshot::Receiver<()>,
    resume: Option<Box<Snapshot>>,
}

/// 同一会话只启动一次。重试必须与原窗口、库、会话、供应商和选择一致。
fn register(input: &Start<'_>, id: &str, vault: &Path) -> Result<Run, CommandError> {
    let (cancel, stop) = oneshot::channel();
    let token = Uuid::now_v7();
    let mut pending = requests()?;
    let resume = if let Some(index) = pending.iter().position(|p| p.id == id) {
        let previous = &pending[index];
        let Stage::Retry(snapshot) = &previous.stage else {
            return Err(expired());
        };
        if previous.owner != input.owner
            || previous.root != vault
            || previous.session != input.session
            || previous.provider != input.provider
            || snapshot.scope != input.paths
        {
            return Err(expired());
        }
        let Stage::Retry(saved) = pending.swap_remove(index).stage else {
            return Err(expired());
        };
        Some(saved)
    } else {
        None
    };
    if pending.len() >= 16
        || pending.iter().any(|p| {
            p.root == vault && p.session == input.session && !matches!(p.stage, Stage::Retry(_))
        })
    {
        return Err(CommandError::validation("已有学习笔记正在整理或等待保存"));
    }
    pending.push(Pending {
        id: id.into(),
        owner: input.owner.into(),
        session: input.session.into(),
        provider: input.provider.into(),
        root: vault.into(),
        created: Instant::now(),
        token,
        cancel,
        stage: Stage::Running,
    });
    Ok(Run {
        lease: Lease(token),
        stop,
        resume,
    })
}

/// 保留模型实际收到的 JSON 结构，字段内的换行和引号先还原再脱敏。
fn display_input(raw: &str) -> String {
    /// 仅当正文确实命中脱敏规则时重编码，保留未命中请求的原始格式和字段次序。
    fn redact(value: &mut serde_json::Value, changed: &mut bool) {
        use serde_json::Value;
        match value {
            Value::String(text) => {
                let safe = study_display_text(text);
                if safe != *text {
                    *changed = true;
                    *text = safe;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| redact(v, changed)),
            Value::Object(fields) => fields.values_mut().for_each(|v| redact(v, changed)),
            _ => {}
        }
    }
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return study_display_text(raw);
    };
    let mut changed = false;
    redact(&mut value, &mut changed);
    if changed {
        value.to_string()
    } else {
        raw.to_owned()
    }
}

/// 只投递到发起窗口。详情不带认证、请求头、推理或协议重放，也不写入会话文件。
fn send_progress(
    app: &AppHandle,
    owner: &str,
    mut progress: Progress<'_>,
) -> Result<(), CommandError> {
    if let Some(call) = &mut progress.call {
        call.input = display_input(&call.input);
        call.output = study_display_text(&call.output);
        call.system = study_display_text(&call.system);
        call.error = call.error.as_deref().map(study_display_text);
    }
    app.emit_to(owner, "agent-study-progress", progress)
        .map_err(|_| CommandError::new("AGENT_STUDY_PROGRESS", "无法发送学习笔记进度，请重试"))
}

/// 模型身份锁定到本轮。既有正文只在宿主合并，同一批重试不能发送给切换后的模型。
async fn generate_note(
    app: &AppHandle,
    input: &Start<'_>,
    vault: &Path,
    id: &str,
    lease: &Lease,
    work: &mut Snapshot,
) -> Result<Update, CommandError> {
    let (model, _) = agent_bridge::model(app, input.provider, &Uuid::now_v7().to_string()).await?;
    let model_name = model.context_usage().model;
    if work
        .model
        .as_ref()
        .is_some_and(|previous| previous != &model_name)
    {
        return Err(conflict());
    }
    work.model = Some(model_name.clone());
    let files = AgentFiles::new(vault)?;
    let known = Mutex::new(None::<String>);
    let report = |event: generate::Event| {
        if root(app)? != vault {
            return Err(conflict());
        }
        if !requests()?.iter().any(|p| p.token == lease.0) {
            return Err(expired());
        }
        // 历史没有变化时只读指纹，不为每个分批反复加载长会话。
        let mut last = known.lock().map_err(|_| conflict())?;
        let (revision, changed) = files.observe_history(input.session, last.as_deref())?;
        if changed.is_some() {
            work.check.verify(
                &app.state::<Storage>(),
                vault,
                input.session,
                &work.scope,
                &work.base,
            )?;
            *last = Some(revision);
        }
        drop(last);
        send_progress(
            app,
            input.owner,
            Progress {
                request_id: id,
                session_id: input.session,
                stage: event.stage,
                completed: event.completed,
                total: event.total,
                estimated_input: event.estimated_input,
                dialogues: work.material.dialogues,
                reviews: work.material.counts.iter().sum(),
                words: work.material.words,
                model: &model_name,
                call: event.call,
            },
        )
    };
    let reply = generate::run(&model, &work.material.records, &mut work.cache, &report).await?;
    work.draft(vault, &reply)
}

/// 只有完成的批次和不可变输入暂留在内存，取消与授权失效立即丢弃。无新增不加载模型。
pub(crate) async fn prepare(
    app: &AppHandle,
    mut input: Start<'_>,
) -> Result<StudyDraft, CommandError> {
    let id = input
        .request_id
        .take()
        .unwrap_or_else(|| Uuid::now_v7().to_string());
    Uuid::parse_str(&id).map_err(|_| CommandError::validation("请求 ID 无效"))?;
    let vault = root(app)?;
    input.paths.sort();
    input.paths.dedup();
    let Run {
        lease,
        mut stop,
        resume,
    } = register(&input, &id, &vault)?;
    send_progress(
        app,
        input.owner,
        Progress {
            request_id: &id,
            session_id: input.session,
            stage: "collecting",
            completed: 0,
            total: 0,
            estimated_input: 0,
            dialogues: 0,
            reviews: 0,
            words: 0,
            model: "",
            call: None,
        },
    )?;
    let mut work = match resume {
        Some(s) => s,
        None => Box::new(Snapshot::collect(
            &app.state::<Storage>(),
            &vault,
            input.session,
            &input.paths,
            service::date(now_timestamp(), input.tz_offset_minutes),
            input.recreate,
        )?),
    };
    if work.material.added.is_empty() {
        if work.base.hash.is_none() {
            return Err(service::empty());
        }
        return Ok(StudyDraft {
            id,
            path: work.base.path,
            unchanged: true,
        });
    }
    let result = tokio::select! {
        biased;
        _ = &mut stop => return Err(expired()),
        result = generate_note(app,&input,&vault,&id,&lease,&mut work) => result,
    };
    if root(app)? != vault {
        return Err(conflict());
    }
    match result {
        Ok(update) => {
            let path = update.base.path.clone();
            lease.park(Stage::Ready(Box::new(Draft {
                update,
                check: work.check,
            })))?;
            Ok(StudyDraft {
                id,
                path,
                unchanged: false,
            })
        }
        Err(error) => {
            if !matches!(
                error.code,
                "AGENT_STUDY_EMPTY"
                    | "AGENT_STUDY_CANCELLED"
                    | "AGENT_NOTE_CONFLICT"
                    | "AGENT_SCOPE_DENIED"
                    | "AGENT_SESSION_MISSING"
            ) {
                lease.park(Stage::Retry(work))?;
            }
            Err(error)
        }
    }
}

/// 仅本窗口可消费一次性草稿，提交期间不持有任务锁。
fn take(owner: &str, id: &str) -> Result<(Lease, PathBuf, Box<Draft>), CommandError> {
    let mut pending = requests()?;
    let entry = pending
        .iter_mut()
        .find(|p| p.id == id && p.owner == owner && matches!(p.stage, Stage::Ready(_)))
        .ok_or_else(expired)?;
    let Stage::Ready(draft) = std::mem::replace(&mut entry.stage, Stage::Saving) else {
        return Err(expired());
    };
    Ok((Lease(entry.token), entry.root.clone(), draft))
}

/// 提交失败且原稿仍可用时只重试保存，不再请求模型。版本冲突必须重新生成。
pub(crate) fn save(app: &AppHandle, owner: &str, id: &str) -> Result<AgentChange, CommandError> {
    let (lease, vault, draft) = take(owner, id)?;
    if root(app)? != vault {
        return Err(conflict());
    }
    let update = &draft.update;
    let result = (|| {
        draft.check.verify(
            &app.state::<Storage>(),
            &vault,
            &update.session,
            &update.scope,
            &update.base,
        )?;
        if root(app)? != vault {
            return Err(conflict());
        }
        AgentFiles::new(&vault)?.commit_study(&Uuid::now_v7().to_string(), update.clone())
    })();
    if result.as_ref().is_err_and(|e| {
        !matches!(
            e.code,
            "AGENT_NOTE_CONFLICT"
                | "AGENT_SESSION_MISSING"
                | "VAULT_NOT_OPEN"
                | "AGENT_SCOPE_DENIED"
        )
    }) {
        lease.park(Stage::Ready(draft))?;
    }
    result
}

/// 保存已经进入原子提交时不打断；生成、失败和待保存状态均可主动清理。
pub(crate) fn cancel(owner: &str, id: &str) -> Result<(), CommandError> {
    let mut pending = requests()?;
    if let Some(index) = pending
        .iter()
        .position(|p| p.id == id && p.owner == owner && !matches!(p.stage, Stage::Saving))
    {
        let _ = pending.swap_remove(index).cancel.send(());
    }
    Ok(())
}
