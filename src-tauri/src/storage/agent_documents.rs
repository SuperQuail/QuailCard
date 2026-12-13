//! 每个执行任务拥有独立的 AgentFiles，切库前任务已退出，正文不进入全局状态。
//! 单文件工具在 handler 校验当前范围，搜索只从本次范围取候选，缓存不保存权限或命中列表。
use super::{changes, AgentFiles, CommandError};
use crate::vaultfs::documents::DocumentKind;
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    fs::File,
    io::Read,
    sync::{Arc, Mutex},
    time::SystemTime,
};

pub(super) const MAX_RANGE_READ_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Cache(Mutex<VecDeque<Arc<Document>>>);

#[derive(PartialEq)]
struct Revision {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    change: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64),
}

/// Windows 的 LastWriteTime 可以被编辑器恢复，另取文件系统维护的 ChangeTime。
#[cfg(windows)]
fn change_time(file: &File) -> Option<u64> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[link(name = "kernel32")]
    extern "system" {
        /// FileBasicInfo 由系统写入四个 LARGE_INTEGER 及一个 DWORD，按 8 字节对齐。
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: i32,
            buffer: *mut c_void,
            size: u32,
        ) -> i32;
    }
    let mut basic = [0u64; 5];
    // SAFETY: File 在调用期间保持打开，FileBasicInfo (0) 的输出缓冲区为 40 字节。
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            0,
            basic.as_mut_ptr().cast(),
            std::mem::size_of_val(&basic) as u32,
        )
    };
    (ok != 0 && basic[3] != 0).then_some(basic[3])
}

/// 只信任已打开文件的版本，不能取得变更时间的平台保守地绕过缓存。
fn revision(file: &File) -> Option<Revision> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().ok()?;
    Some(Revision {
        len: meta.len(),
        modified: meta.modified().ok()?,
        created: meta.created().ok(),
        #[cfg(windows)]
        change: change_time(file)?,
        #[cfg(unix)]
        change: meta.ctime_nsec() as u64,
        #[cfg(unix)]
        identity: (meta.dev(), meta.ino(), meta.ctime()),
        #[cfg(not(any(unix, windows)))]
        change: None?,
    })
}

pub(super) struct Document {
    path: String,
    revision: Option<Revision>,
    content: String,
    hash: String,
    derived: Option<String>,
}

impl Document {
    /// 结构化资料只检索解析后的字段，损坏文件不回退到原始 JSON。
    pub(super) fn search_text(&self) -> Option<&str> {
        if DocumentKind::of_path(&self.path) == Some(DocumentKind::Markdown) {
            Some(&self.content)
        } else {
            self.derived.as_deref()
        }
    }

    /// 正文和派生文本都计入容量，固定开销由条目上限约束。
    fn bytes(&self) -> usize {
        self.path.capacity()
            + self.content.capacity()
            + self.derived.as_ref().map_or(0, String::capacity)
    }
}

impl Cache {
    /// 只在调整 LRU 时持锁，失效或无法校验的旧版本直接淘汰。
    fn lookup(&self, path: &str, revision: Option<&Revision>) -> Option<Arc<Document>> {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let index = entries.iter().position(|doc| doc.path == path)?;
        let doc = entries.remove(index)?;
        if doc.revision.as_ref()? != revision? {
            return None;
        }
        entries.push_back(doc.clone());
        Some(doc)
    }

    /// 热文档移到队尾，单项超过预算时仍可返回给调用者。
    fn insert(&self, doc: Arc<Document>) {
        if doc.revision.is_none() || doc.bytes() > MAX_BYTES {
            return;
        }
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|entry| entry.path != doc.path);
        entries.push_back(doc);
        while entries.len() > MAX_ENTRIES
            || entries.iter().map(|e| e.bytes()).sum::<usize>() > MAX_BYTES
        {
            entries.pop_front();
        }
    }
}

impl AgentFiles {
    /// 拒绝路径别名，保证授权字符串与实际用于读取的相对路径完全一致。
    pub(crate) fn exists(&self, path: &str) -> Result<String, CommandError> {
        let absolute = self.vault.agent_document_path(path)?;
        if path.contains("//") || !absolute.is_file() {
            self.documents.lookup(path, None);
            return Err(CommandError::new(
                "NOTE_NOT_FOUND",
                "引用资料已失效，请重新选择",
            ));
        }
        Ok(path.to_owned())
    }

    /// 文件夹已由发送端展开。先校验全部路径，不能因去重、失效或结果截断变成全库授权。
    pub(crate) fn validate_selection(&self, paths: &[String]) -> Result<Vec<String>, CommandError> {
        let mut seen = HashSet::new();
        paths
            .iter()
            .filter(|p| seen.insert(p.as_str()))
            .map(|path| self.exists(path))
            .collect()
    }

    /// 旧摘要可能混有已撤回的资料。以最后一条历史消息为界，仅重置模型上下文，保留本地记录。
    pub(crate) fn restrict_history(session: &mut super::AgentSession, paths: &[String]) {
        if paths.is_empty() {
            return;
        }
        let allowed: HashSet<_> = paths.iter().collect();
        if !session.selected_paths.is_empty()
            && session.selected_paths.iter().all(|p| allowed.contains(p))
        {
            return;
        }
        if let Some(last) = session.messages.last() {
            session.scope_through = Some(last.id.clone());
            session.summary_through = Some(last.id.clone());
            session.summary = super::AgentSession::SCOPE_NOTICE.into();
        }
    }

    /// 只有显式空范围允许枚举全库，禁止从缓存反推候选集合。
    pub(super) fn search_paths(&self, scope: &[String]) -> Result<Vec<String>, CommandError> {
        if scope.is_empty() {
            self.vault.agent_document_paths()
        } else {
            self.validate_selection(scope)
        }
    }

    /// 全库遇到不可读或过大的资料跳过，指定范围则向用户返回错误。
    pub(super) fn search_document(
        &self,
        path: &str,
        whole: bool,
    ) -> Result<Option<Arc<Document>>, CommandError> {
        match self.document(path, MAX_RANGE_READ_BYTES) {
            Err(_) if whole => Ok(None),
            result => result.map(Some),
        }
    }

    /// 分页读取可接受更大的文档，缓存命中不会放宽普通读取上限。
    pub(crate) fn read_large(&self, path: &str) -> Result<Value, CommandError> {
        self.read_document(path, MAX_RANGE_READ_BYTES)
    }

    /// 返回副本，避免调用方修改共享的解析结果。
    pub(super) fn read_document(&self, path: &str, limit: u64) -> Result<Value, CommandError> {
        let doc = self.document(path, limit)?;
        Ok(json!({"path":path,"content":doc.content,"hash":doc.hash}))
    }

    /// 每次命中前重新过沙箱并以只读方式打开，拒绝已移动、删除、替换为链接或失去权限的文件。
    fn document(&self, path: &str, limit: u64) -> Result<Arc<Document>, CommandError> {
        let result = self.load_document(path, limit);
        if result.is_err() {
            self.documents.lookup(path, None);
        }
        result
    }

    /// 读取期间再次检查版本和实际字节数，避免写入中的快照成为下一次命中。
    fn load_document(&self, path: &str, limit: u64) -> Result<Arc<Document>, CommandError> {
        let absolute = self.vault.agent_document_path(path)?;
        if path.contains("//") || !absolute.is_file() {
            return Err(CommandError::new(
                "NOTE_NOT_FOUND",
                "引用资料已失效，请重新选择",
            ));
        }
        let file = File::open(absolute)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > limit {
            return Err(CommandError::validation(format!(
                "文档不可读取或超过 {} KiB 上限",
                limit / 1024
            )));
        }
        let before = revision(&file);
        if let Some(doc) = self.documents.lookup(path, before.as_ref()) {
            return Ok(doc);
        }
        let mut content = String::with_capacity(meta.len() as usize);
        (&file).take(limit + 1).read_to_string(&mut content)?;
        if content.len() as u64 != meta.len() || before != revision(&file) {
            return Err(CommandError::validation("资料正在修改，请重试"));
        }
        let derived = match DocumentKind::of_path(path) {
            Some(DocumentKind::WordGroup) => crate::word_group::parse(&content)
                .ok()
                .map(|doc| crate::word_group::search_text(&doc)),
            Some(DocumentKind::CardDeck) => crate::card_deck::parse(&content)
                .ok()
                .map(|doc| crate::card_deck::search_text(&doc)),
            _ => None,
        };
        let doc = Arc::new(Document {
            path: path.to_owned(),
            revision: before,
            hash: changes::hash(&content),
            content,
            derived,
        });
        self.documents.insert(doc.clone());
        Ok(doc)
    }
}

#[cfg(test)]
#[path = "agent_document_tests.rs"]
mod tests;
