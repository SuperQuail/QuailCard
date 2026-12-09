//! MCP 服务层依赖的窄端口抽象。
//!
//! 隔离 Tauri 运行时、具体存储与网络实现，使 MCP 协议与工具层可直接进行离线单测。

use std::{future::Future, path::PathBuf, pin::Pin};

use serde_json::Value;

use crate::{
    agent_models::{AgentChange, AgentMemory},
    error::CommandError,
    models::{
        AdoptCardsInput, AdoptCardsResult, Backlink, CardInput, NoteCard, NoteSummary, ReviewCard,
        ReviewQueueFilter, StudyDashboard, StudyStats,
    },
    services::agent_ports::PreparedGeneration,
};

/// MCP 异步端口统一的 Future 别名。
pub(crate) type McpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, CommandError>> + Send + 'a>>;

/// MCP 工具与资源执行所依赖的宿主窄端口集合。
pub(crate) trait McpHost: Send + Sync {
    /// 返回当前已打开的 Vault 根目录；未打开时返回 None。
    fn vault_root(&self) -> Result<Option<PathBuf>, CommandError>;

    /// 搜索或列出当前 Vault 内的文档（.md / .qword / .qdeck）。
    fn search_notes(&self, query: &str) -> Result<Value, CommandError>;

    /// 读取指定文档原文与 SHA-256 哈希（256 KiB 内）。
    fn read_note(&self, path: &str) -> Result<Value, CommandError>;

    /// 读取指定文档原文与 SHA-256 哈希（放宽至 4 MiB，供按范围切片、大纲提取与结构化分页使用）。
    fn read_note_full(&self, path: &str) -> Result<Value, CommandError>;

    /// 轻量校验文档存在并返回规范化相对路径，不整篇读盘。
    fn document_exists(&self, path: &str) -> Result<String, CommandError>;

    /// 从内存索引列出全部知识库文档摘要（含标签、别名与卡片统计）。
    fn list_notes<'a>(&'a self) -> McpFuture<'a, Vec<NoteSummary>>;

    /// 查询指向指定 Markdown 笔记的全部反向链接。
    fn get_backlinks<'a>(&'a self, path: &'a str) -> McpFuture<'a, Vec<Backlink>>;

    /// 读取指定文档下某张卡片的完整字段。
    fn get_card<'a>(
        &'a self,
        note_path: &'a str,
        card_id: &'a str,
    ) -> McpFuture<'a, Option<NoteCard>>;

    /// 原子写入文档、持久化可撤销变更记录，并同步索引/派生卡片与前端刷新事件。
    fn apply_note_change<'a>(
        &'a self,
        operation_id: &'a str,
        path: &'a str,
        content: &'a str,
        expected_hash: Option<&'a str>,
    ) -> McpFuture<'a, AgentChange>;

    /// 读取已有结构化文档（.qword / .qdeck）原文；文件不存在返回 None。
    fn load_structured_doc<'a>(&'a self, path: &'a str) -> McpFuture<'a, Option<String>>;

    /// 批量查询随应用打包的只读 ECDICT 英汉词典。
    fn lookup_dictionary<'a>(&'a self, args: &'a Value) -> McpFuture<'a, Value>;

    /// 列出指定文档关联的卡片摘要。
    fn list_cards<'a>(&'a self, note_path: &'a str) -> McpFuture<'a, Value>;

    /// 删除指定文档下的一张卡片并通知前端刷新。
    fn delete_card<'a>(&'a self, note_path: &'a str, card_id: &'a str) -> McpFuture<'a, Value>;

    /// 为已存在的 Markdown 笔记新增或更新单张卡片并通知前端刷新。
    fn save_card<'a>(&'a self, input: CardInput) -> McpFuture<'a, NoteCard>;

    /// 为指定笔记准备固定材料快照的拆卡会话。
    fn prepare_generation<'a>(
        &'a self,
        path: &'a str,
        kind: &'a str,
    ) -> McpFuture<'a, PreparedGeneration>;

    /// 采纳已校验的拆卡草稿并通知前端刷新。
    fn adopt_generated_cards<'a>(
        &'a self,
        input: AdoptCardsInput,
    ) -> McpFuture<'a, AdoptCardsResult>;

    /// 运行 B 站视频字幕转录任务（不依赖内置模型供应商）。
    fn video_transcript<'a>(&'a self, url: &'a str, options: &'a Value) -> McpFuture<'a, Value>;

    /// 运行 B 站视频整理笔记任务（使用当前活动模型供应商）。
    fn video_note<'a>(&'a self, url: &'a str, options: &'a Value) -> McpFuture<'a, Value>;

    /// 按字符偏移分页读取视频转录全文。
    fn video_transcript_read<'a>(
        &'a self,
        task_id: &'a str,
        offset: usize,
        limit: usize,
    ) -> McpFuture<'a, Value>;

    /// 抽取视频指定秒数画面，返回附件路径与 JPEG Base64 载荷。
    fn video_shot<'a>(&'a self, task_id: &'a str, at: f64) -> McpFuture<'a, Value>;

    /// 按筛选条件查询只读复习队列。
    fn get_review_queue<'a>(&'a self, filter: ReviewQueueFilter) -> McpFuture<'a, Vec<ReviewCard>>;

    /// 查询学习看板汇总与近 12 周热力图。
    fn get_study_dashboard<'a>(&'a self, tz_offset_minutes: i32) -> McpFuture<'a, StudyDashboard>;

    /// 查询学习统计摘要（供资源快照使用）。
    fn get_study_stats<'a>(&'a self) -> McpFuture<'a, StudyStats>;

    /// 查询当前 Vault 已索引文档数量（供资源快照使用）。
    fn note_count<'a>(&'a self) -> McpFuture<'a, usize>;

    /// 按 changeId 查询改动记录与当前文件核对状态。
    fn get_change(&self, change_id: &str) -> Result<AgentChange, CommandError>;

    /// 按 changeId 撤销改动、刷新索引与卡片并通知前端。
    fn undo_change<'a>(&'a self, change_id: &'a str) -> McpFuture<'a, AgentChange>;

    /// 读取长期学习偏好（.quailcard/agent/.memory.json）。
    fn get_memory(&self) -> Result<AgentMemory, CommandError>;

    /// 保存长期学习偏好并通知前端。
    fn save_memory<'a>(&'a self, content: &'a str) -> McpFuture<'a, AgentMemory>;
}
