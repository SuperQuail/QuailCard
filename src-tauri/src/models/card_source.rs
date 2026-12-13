use serde::{Deserialize, Serialize};

/// 与笔记原文关联的 UTF-16 选区快照。
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct CardSource {
    /// 编辑器 UTF-16 偏移，只在摘录与上下文吻合时用于定位。
    pub from: usize,
    pub to: usize,
    pub excerpt: String,
    pub prefix: String,
    pub suffix: String,
    /// 采集时的闭区间行号，旧选区可在读取时按原文推导。
    pub start_line: Option<usize>,
    pub end_line: Option<usize>,
    pub heading: Option<String>,
    pub block_id: Option<String>,
    /// 原题、改写、拓展或未判定。历史文件缺失时只在查询结果里补为 unknown。
    pub relation: Option<String>,
    /// 只校验摘录，笔记其他部分变化不应使来源过期。
    pub excerpt_hash: Option<String>,
    /// 采集时的全文摘要。历史数据缺失时保持未知。
    pub source_version: Option<String>,
    /// 明确标记的块内容摘要，用于识别选区以外的块内改写。
    pub block_hash: Option<String>,
}

impl CardSource {
    /// 生成、采纳和编辑使用相同的关系词表，定位成功本身只证明有出处。
    pub(crate) const RELATIONS: &[&str] = &["direct", "derived", "extended", "unknown"];

    /// 历史记录可能缺字段，或来自支持其他关系的版本。查询不改写持久化数据。
    pub(crate) fn relation_or_unknown(&self) -> &str {
        self.relation
            .as_deref()
            .filter(|value| Self::RELATIONS.contains(value))
            .unwrap_or("unknown")
    }
}
