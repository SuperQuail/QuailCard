//! 独立模型请求在编辑器保存锁外完成。每个草稿只允许发起窗口在原知识库提交一次。
#[path = "services/agent_study.rs"]
mod service;
#[cfg(test)]
#[path = "agent_study_tests.rs"]
mod tests;
use crate::{
    agent_bridge,
    agent_models::AgentChange,
    error::CommandError,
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
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Serialize)]
pub struct StudyDraft {
    pub id: String,
    pub path: String,
    pub unchanged: bool,
}

struct Pending {
    id: String,
    owner: String,
    root: PathBuf,
    created: Instant,
    token: Uuid,
    cancel: oneshot::Sender<()>,
    update: Option<Update>,
}
static REQUESTS: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// 丢弃过期草稿时关闭取消通道，运行中的请求也不会留下可提交身份。
fn requests() -> Result<std::sync::MutexGuard<'static, Vec<Pending>>, CommandError> {
    let mut pending = REQUESTS
        .lock()
        .map_err(|_| CommandError::new("INTERNAL_ERROR", "笔记草稿暂时不可用"))?;
    pending.retain(|p| p.created.elapsed() < Duration::from_secs(600));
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

/// 接收前端可提前取消的 UUID，但真实操作日志始终使用另外生成的身份。
pub(crate) async fn prepare(
    app: &AppHandle,
    owner: &str,
    session: &str,
    provider: &str,
    paths: Vec<String>,
    request_id: Option<String>,
    tz_offset_minutes: i32,
) -> Result<StudyDraft, CommandError> {
    let date = service::date(now_timestamp(), tz_offset_minutes);
    let id = request_id.unwrap_or_else(|| Uuid::now_v7().to_string());
    Uuid::parse_str(&id).map_err(|_| CommandError::validation("请求 ID 无效"))?;
    let vault = root(app)?;
    let token = Uuid::now_v7();
    let (cancel, mut stop) = oneshot::channel();
    {
        let mut pending = requests()?;
        if pending.len() >= 16 || pending.iter().any(|p| p.id == id) {
            return Err(CommandError::validation("笔记请求重复或过多，请稍后重试"));
        }
        pending.push(Pending {
            id: id.clone(),
            owner: owner.into(),
            root: vault.clone(),
            created: Instant::now(),
            token,
            cancel,
            update: None,
        });
    }
    let result = tokio::select! {
        biased;
        _=&mut stop=>return Err(expired()),
        result=generate(app,&vault,session,provider,paths,&date)=>result,
    };
    let current = root(app);
    let mut pending = requests()?;
    let index = pending
        .iter()
        .position(|p| p.token == token)
        .ok_or_else(expired)?;
    let mut entry = pending.swap_remove(index);
    if current? != vault {
        return Err(conflict());
    }
    let (path, update) = result?;
    let unchanged = update.is_none();
    if !unchanged {
        entry.update = update;
        entry.created = Instant::now();
        pending.push(entry);
    }
    Ok(StudyDraft {
        id,
        path,
        unchanged,
    })
}

/// 只发送新学习内容和范围内观察，旧笔记仅在本地拼接，避免模型重写或泄露原文。
async fn generate(
    app: &AppHandle,
    vault: &std::path::Path,
    session_id: &str,
    provider: &str,
    paths: Vec<String>,
    date: &str,
) -> Result<(String, Option<Update>), CommandError> {
    let files = AgentFiles::new(vault)?;
    let session = files.study_session(session_id)?;
    let scope = files.study_scope(&paths)?;
    let mut base = files.study_base(session_id)?;
    let mut material = service::Material::collect(&session, &base.seen, &scope);
    let reviews = app
        .state::<Storage>()
        .study_reviews(vault, &session, &scope)?;
    let review_keys = reviews.iter().map(|r| r.key.clone()).collect();
    files.validate_review_sources(&reviews)?;
    for review in reviews {
        if !base.seen.contains(&review.key) {
            material.review(
                review.key,
                review.path,
                review.question,
                review.answer,
                review.rating,
            );
        }
    }
    if material.added.is_empty() {
        return if base.hash.is_some() {
            Ok((base.path, None))
        } else {
            Err(service::empty())
        };
    }
    let original = files.study_original(&base)?;
    let context = files.learning_note_context(session_id, &scope)?;
    let prompt = material.prompt(&context)?;
    let (model, _) = agent_bridge::model(app, provider, &Uuid::now_v7().to_string()).await?;
    if root(app)? != vault {
        return Err(conflict());
    }
    let reply = service::request(&model, service::NOTE, &prompt).await?;
    let (name, body) = material.render(&reply, &original, date)?;
    if base.hash.is_none() {
        base.path = files.study_path(&name)?;
    }
    Ok((
        base.path.clone(),
        Some(Update {
            session: session_id.into(),
            scope,
            base,
            review_keys,
            added: material.added,
            body,
        }),
    ))
}

/// 只消耗已准备好的本窗口草稿，不持有请求锁执行磁盘操作。
fn take(owner: &str, id: &str) -> Result<(PathBuf, Update), CommandError> {
    let mut pending = requests()?;
    let index = pending
        .iter()
        .position(|p| p.id == id && p.owner == owner && p.update.is_some())
        .ok_or_else(expired)?;
    let entry = pending.swap_remove(index);
    Ok((entry.root, entry.update.ok_or_else(expired)?))
}

/// 提交不再调用模型，索引由 coordinateAgentWrite 在提交完成后统一刷新。
pub(crate) fn save(app: &AppHandle, owner: &str, id: &str) -> Result<AgentChange, CommandError> {
    let (vault, update) = take(owner, id)?;
    if root(app)? != vault {
        return Err(conflict());
    }
    let files = AgentFiles::new(&vault)?;
    let session = files.study_session(&update.session)?;
    let reviews = app
        .state::<Storage>()
        .study_reviews(&vault, &session, &update.scope)?;
    if reviews.iter().map(|r| &r.key).ne(update.review_keys.iter()) {
        return Err(conflict());
    }
    files.validate_review_sources(&reviews)?;
    files.commit_study(&Uuid::now_v7().to_string(), update)
}

/// 无论生成中还是待保存，取消都只操作内存，重复取消无副作用。
pub(crate) fn cancel(owner: &str, id: &str) -> Result<(), CommandError> {
    let mut pending = requests()?;
    if let Some(index) = pending.iter().position(|p| p.id == id && p.owner == owner) {
        let _ = pending.swap_remove(index).cancel.send(());
    }
    Ok(())
}
