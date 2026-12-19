use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 会话按知识库持久化，旧文件缺失字段取默认值。
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSession {
    pub format_version: u64,
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub messages: Vec<AgentMessage>,
    pub summary: String,
    /// 摘要覆盖到的最后一条消息身份，避免恢复时按条数误删新目标。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary_through: Option<String>,
    /// 资料范围收窄前的最后一条消息。摘要向前推进不得移动这条授权边界。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_through: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<AgentContextUsage>,
    pub selected_paths: Vec<String>,
    /// 子会话的笔记写入授权：父级在派生时授予并持久化；空表示只读。
    ///
    /// 根会话为空表示整库，绝不落盘成"无限制"授予；旧文件缺字段按只读读取。
    pub write_scope: Vec<String>,
    /// 子会话固定父身份，根会话为空。
    pub parent_session_id: Option<String>,
    pub delegation_depth: u32,
    /// Fork 只复制此位置之前已经结束轮次的消息。
    pub completed_message_count: usize,
    pub children: Vec<String>,
    pub goal: Option<crate::agent_autonomy_models::Goal>,
    pub plan: crate::agent_autonomy_models::Plan,
    /// 用户主动分叉创建时的源会话与截断消息身份，仅用于展示，不影响权限边界。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branched_from_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branched_from_message_id: Option<String>,
}

/// 当前输入含命中缓存；累计量只在取得回复后增加，组成项始终为估算。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentContextUsage {
    pub provider_id: String,
    pub model: String,
    pub context_window: Option<u64>,
    pub reserved_output_tokens: u64,
    pub input_tokens: u64,
    pub estimated: bool,
    pub system_tokens: u64,
    pub history_tokens: u64,
    pub tool_tokens: u64,
    pub memory_tokens: u64,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_estimated: bool,
    pub compression: Option<AgentCompression>,
}

/// 保存同一次请求压缩前后的本地测量，绝不拿两次供应商计费量做差。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCompression {
    pub before_tokens: u64,
    pub after_tokens: u64,
    pub manual: bool,
}

impl AgentContextUsage {
    /// 小窗口不能被默认输出上限全部占满，实际请求也使用相同的预留值。
    pub(crate) fn for_model(config: &crate::models::ProviderConfig) -> Self {
        let window = config
            .active_model()
            .and_then(|entry| entry.context_window)
            .filter(|n| *n > 0);
        let output = u64::from(config.max_output_tokens());
        Self {
            provider_id: config.id.clone(),
            model: config.model.clone(),
            context_window: window,
            reserved_output_tokens: window.map_or(output, |limit| {
                // 显式设置优先，仅在输出将占满窗口或未配置时限制默认值。
                let explicit = config
                    .active_model()
                    .and_then(|entry| entry.max_output_tokens);
                if explicit.is_some_and(|value| value > 0) && output < limit {
                    output
                } else {
                    output.min((limit / 4).max(1))
                }
            }),
            estimated: true,
            ..Default::default()
        }
    }
}

/// 消息块由注册组件解释，工具结果仅包含安全内容。
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub kind: String,
    pub data: Value,
}

/// 工具历史只公开封闭状态，不把内部错误或供应商状态字符串当作界面契约。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentToolState {
    /// 尚无完成收据；不代表重新打开会话时会自动执行。
    Running,
    /// 已保存的中立收据明确报告成功。
    Ok,
    /// 失败或记录无法安全识别时保守降级。
    #[default]
    #[serde(other)]
    Error,
}

/// 单条安全工具摘要；仅允许类型白名单参数和统计，原始正文、协议身份和凭据不可进入。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentToolRow {
    /// 从本地消息身份和索引派生，绝不使用供应商调用 ID。
    pub id: String,
    /// 只允许注册表中的名称，否则固定为 unknown_tool。
    pub name: String,
    /// 仅允许 running、ok、error 三种公开状态。
    pub state: AgentToolState,
    /// 静态文案可拼接已校验计数，不拼接自由文本或错误正文。
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<AgentToolDetail>,
    /// 只允许已知错误码，未知代码不回显。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error_code: String,
    /// 仅对可按当前知识库权限重新定位的调用提供懒加载入口。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<ToolDelivery>,
}

/// 只描述该调用后的首次模型请求。请求异常时无法断言服务端是否收到了内容。
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ToolDelivery {
    Pending,
    Sent,
    Compressed,
    Omitted,
    NotSent,
    #[default]
    #[serde(other)]
    Unknown,
}

/// 仅在用户展开工具时返回；含脱敏业务内容，不含供应商回放或认证上下文。
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolInspection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_arguments: Option<Value>,
    pub delivery: ToolDelivery,
    pub partial_arguments: bool,
    pub truncated: bool,
    pub image_count: u64,
    pub sent_image_count: u64,
    pub thumbnails: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub result_chars: usize,
    pub sent_chars: usize,
}

/// 标签来自静态白名单，值仅为有界数字、布尔描述或标准 UUID。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentToolDetail {
    pub label: String,
    pub value: String,
}

/// tool_calls 消息的附加数据；旧文件缺少字段时按空工具列表读取。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentToolCalls {
    /// 工具顺序与供应商中立调用记录一致。
    pub rows: Vec<AgentToolRow>,
}

/// 每轮固定供应商与资料范围，重试必须复用请求身份。
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInput {
    pub session_id: String,
    pub request_id: String,
    pub content: String,
    pub provider_id: String,
    pub selected_paths: Vec<String>,
    #[serde(default)]
    pub images: Vec<crate::models::GenerationImage>,
    /// 可选引用的历史消息身份；由后端在当前授权范围内核验并恢复引用内容。
    #[serde(default)]
    pub quote_message_id: Option<String>,
}

impl AgentInput {
    /// 在任务登记前限制附件大小并验证编码，禁止无效图片进入历史文件。
    pub(crate) fn validate_images(&self) -> Result<(), crate::error::CommandError> {
        use crate::error::CommandError;
        use base64::Engine as _;
        if self.images.len() > 4 {
            return Err(CommandError::validation("一次最多发送 4 张图片"));
        }
        let mut total = 0;
        for image in &self.images {
            if image.name.trim().is_empty()
                || image.name.chars().count() > 255
                || !["image/png", "image/jpeg", "image/webp"].contains(&image.mime_type.as_str())
                || image.data_base64.len() > 7 * 1024 * 1024
            {
                return Err(CommandError::validation(
                    "图片名称、格式或大小无效，仅支持 PNG、JPG 和 WebP",
                ));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&image.data_base64)
                .map_err(|_| CommandError::validation("图片编码无效"))?;
            if bytes.is_empty() || bytes.len() > 5 * 1024 * 1024 {
                return Err(CommandError::validation("单张图片大小必须在 5 MiB 以内"));
            }
            total += bytes.len();
        }
        if total > 15 * 1024 * 1024 {
            return Err(CommandError::validation("图片总大小不能超过 15 MiB"));
        }
        Ok(())
    }
}

/// 重新生成指定消息所属轮次的输入；原用户正文、图片和引用由后端从历史恢复。
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRegenerateInput {
    pub session_id: String,
    pub message_id: String,
    pub request_id: String,
    pub provider_id: String,
    pub selected_paths: Vec<String>,
}

/// 仅供发起窗口显示的实时摘要，操作参数和一次性许可都不进入会话历史。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCardConfirmation {
    pub operation_id: String,
    pub path: String,
    pub action: &'static str,
    pub count: usize,
    pub total_changes: usize,
    pub titles: Vec<String>,
}

/// 状态查询返回完整快照，递增序号用于丢弃迟到响应。
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub id: String,
    pub session_id: String,
    pub state: String,
    pub sequence: u64,
    pub text: String,
    pub text_message_id: String,
    /// 当前步骤的推理文本；与 reasoning_message_id 一起用于实时展示与中断收尾。
    pub reasoning: String,
    pub reasoning_message_id: String,
    pub phase: String,
    pub pending_card_confirmation: Option<PendingCardConfirmation>,
    pub pending_write: Option<String>,
    pub pending_write_id: Option<String>,
    pub error: Option<String>,
    pub goal_phase: String,
    pub waiting_reason: Option<String>,
}

/// 写前日志保存恢复内容，不能将正文写入调试日志。
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentChange {
    pub format_version: u64,
    pub id: String,
    pub path: String,
    pub before: Option<String>,
    pub after: String,
    pub before_hash: Option<String>,
    pub after_hash: String,
    pub state: String,
}

/// 长期记忆仅由显式用户动作保存。
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentMemory {
    pub format_version: u64,
    pub content: String,
}
