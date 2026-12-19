use super::learning_observation as learning;
use crate::ai::tools::spec::{ToolEffect, ToolSpec};
use crate::ai::ToolDefinition;
use crate::services::agent_ports::{
    AgentCards, AgentFuture, AgentLearning, AgentRepository, AgentVideo, AgentWordGroups,
    PreparedGeneration,
};
use crate::services::agent_write_scope::WriteAuthority;
use crate::services::generation_ports::DictionaryLookup;
use crate::{agent_models::AgentMessage, error::CommandError};
use serde_json::{json, Value};

#[path = "agent_card_deck_handlers.rs"]
mod card_deck_handlers;
#[path = "agent_card_tools.rs"]
mod card_registry;
#[path = "agent_card_confirmation.rs"]
pub(super) mod confirmation;
#[path = "agent_handlers.rs"]
mod handlers;
#[path = "agent_video_tools.rs"]
mod video_options;
use video_options::{
    note_tool, read_transcript_tool, shot_tool, transcript_tool, validate_video_args, video_schema,
    video_sync,
};

type Handler = dyn Fn(&ToolContext<'_>, &Value) -> Result<ToolOutcome, CommandError> + Send + Sync;
type AsyncHandler = for<'a, 'b> fn(&'a ToolContext<'b>, &'a Value) -> AgentFuture<'a, ToolOutcome>;
pub(super) struct RegisteredTool {
    pub spec: ToolSpec,
    pub handler: Box<Handler>,
    pub async_handler: Option<AsyncHandler>,
}
pub(super) struct ToolContext<'a> {
    pub repository: &'a dyn AgentRepository,
    pub learning: &'a dyn AgentLearning,
    /// 视频能力：Agent 只提交链接，不接触下载与转写细节。
    pub video: &'a dyn AgentVideo,
    /// 词典查询：Agent 只提交词条，校验、截断与占位规则复用生成流程。
    pub dictionary: &'a dyn DictionaryLookup,
    /// 读写卡片只经过授权范围内的结构化操作。
    pub cards: &'a dyn AgentCards,
    /// 单词组：写入后由用例层同步索引与卡片，模型不碰页 id。
    pub word_groups: &'a dyn AgentWordGroups,
    pub scope: &'a [String],
    /// 本会话的笔记写入授权：根为整库，子代理只拥有父级授予的路径。
    pub write_scope: WriteAuthority<'a>,
    pub operation: &'a str,
    pub control: Option<&'a crate::services::agent_tasks::AgentControl>,
}
#[derive(Default)]
pub(super) struct ToolOutcome {
    pub value: Value,
    pub message: Option<AgentMessage>,
    pub pause: bool,
    /// 拆卡模式准备结果；由 Agent 循环安装成生成上下文并切换到生成工具集。
    pub generation: Option<PreparedGeneration>,
    /// 需要回给模型的画面；图片只在本轮历史里传输，不写进会话文件。
    pub images: Vec<ToolImage>,
}

/// 工具结果里的图片；Base64 是回合内数据，不进入持久化与会话摘录。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ToolImage {
    pub mime: String,
    pub data_base64: String,
}

impl ToolImage {
    /// 历史消息使用 data URL，adapter 会把它还原成供应商的图片块。
    pub(super) fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data_base64)
    }
}

/// 工具结果消息：有画面时使用内容块数组，否则保持纯文本字符串。
pub(super) fn tool_message(call_id: &str, value: &Value, images: &[ToolImage]) -> Value {
    let text = value.to_string();
    if images.is_empty() {
        return json!({"role": "tool", "tool_call_id": call_id, "content": text});
    }
    let mut content = vec![json!({"type": "text", "text": text})];
    content.extend(
        images
            .iter()
            .map(|image| json!({"type": "image_url", "image_url": {"url": image.data_url()}})),
    );
    json!({"role": "tool", "tool_call_id": call_id, "content": content})
}

/// 工具清单与执行器共用注册表，模型不能构造未注册动作。
pub(super) fn registry() -> Vec<RegisteredTool> {
    turn_registry(String::new(), String::new(), true)
}

/// 绑定当前运行身份，避免并行会话串写，关闭时不提供两个学习工具。
pub(super) fn turn_registry(
    session: String,
    request: String,
    enabled: bool,
) -> Vec<RegisteredTool> {
    let mut tools = base_registry();
    tools.extend(card_registry::registry());
    if enabled {
        tools.push(
            tool(
                learning::RECORD,
                learning::DESCRIPTION,
                learning::properties(),
                learning::REQUIRED,
                false,
                move |context, args| {
                    context
                        .repository
                        .record_progress(&session, &request, args)?;
                    Ok(ToolOutcome {
                        value: json!({"saved":true}),
                        ..Default::default()
                    })
                },
            )
            .with_effect(ToolEffect::Mutate),
        );
        tools.push(tool(
            learning::QUERY,
            "按当前资料范围从新到旧查询历史。limit=1 最近一次，offset 分页，include 选择内容",
            learning::filters(),
            learning::FILTERS,
            false,
            handlers::get_learning_progress,
        ));
    }
    tools
}

/// 不依赖会话身份的基础工具。
fn base_registry() -> Vec<RegisteredTool> {
    vec![
        tool(
            "search_notes",
            "按关键词检索当前允许范围的笔记；空关键词列出笔记",
            json!({"query":{"type":"string"}}),
            &["query"],
            false,
            handlers::search,
        ),
        tool(
            "read_note",
            "读取 Markdown 笔记、单词组或独立卡组（JSON 原文）的分页窗口（带行号与 hash）；用返回的 nextOffset 继续读到结尾，编辑前必须完整读取",
            json!({"path":{"type":"string"},"offset":{"type":"integer","minimum":1},"limit":{"type":"integer","minimum":1,"maximum":2000}}),
            &["path"],
            false,
            handlers::read,
        ),
        tool(
            "create_note",
            "创建新 Markdown 笔记，不能覆盖同名文件；单词组请用 create_word_group，独立卡组请用 create_card_deck",
            json!({"path":{"type":"string"},"content":{"type":"string"}}),
            &["path", "content"],
            true,
            handlers::create,
        ),
        tool(
            "edit_note",
            "以完整新正文修改 Markdown 笔记，必须提交刚读取的 hash；单词组请用 update_word_group，独立卡组请用 update_card_deck",
            json!({"path":{"type":"string"},"content":{"type":"string"},"expectedHash":{"type":"string"}}),
            &["path", "content", "expectedHash"],
            true,
            handlers::edit,
        ),
        tool(
            "create_word_group",
            "创建单词组（.qword）：提交单词列表，后端生成页 id，保存后自动生成听写卡片；不能覆盖同名文件",
            json!({"path":{"type":"string"},"words":word_group_entries_schema()}),
            &["path", "words"],
            true,
            handlers::create_word_group_sync,
        )
        .with_async(handlers::create_word_group),
        tool(
            "update_word_group",
            "更新单词组，每次最多 50 项，提交刚读取的 hash。改写请传已有 cardId（也支持 pageId），省略时按单词匹配。未提交页默认保留，可归档，移入回收站须明确授权。",
            crate::structured_update::properties("words", word_group_entries_schema()),
            &["path", "words", "expectedHash"],
            true,
            handlers::update_word_group_sync,
        )
        .with_async(handlers::update_word_group),
        tool(
            "create_card_deck",
            "创建独立卡组（.qdeck，不依赖 Markdown 笔记）：提交问答（qa，可带 rubric 采分点）或填空（cloze，用 {{c1::关键词}} 标记）卡片列表，后端生成页 id 并自动物化复习卡片；不能覆盖同名文件",
            json!({"path":{"type":"string"},"cards":card_deck_handlers::card_deck_entries_schema()}),
            &["path", "cards"],
            true,
            card_deck_handlers::create_card_deck_sync,
        )
        .with_async(card_deck_handlers::create_card_deck),
        tool(
            "update_card_deck",
            "更新独立卡组，每次最多 50 项，提交刚读取的 hash。改写请传已有 cardId，省略时按题型和题干匹配。未提交页默认保留，可归档，移入回收站须明确授权。",
            crate::structured_update::properties("cards", card_deck_handlers::card_deck_entries_schema()),
            &["path", "cards", "expectedHash"],
            true,
            card_deck_handlers::update_card_deck_sync,
        )
        .with_async(card_deck_handlers::update_card_deck),
        tool(
            "start_review",
            "展示复习卡等待用户作答。today 到期，notes 指定资料，cards 指定卡片，weak 错题及最近困难，wrong 错题，new 新卡，random 随机。路径与卡片取交集，不能超出引用。仅练习时传 practiceOnly=true，否则计入排期。",
            json!({
                "mode":{"type":"string","enum":["today","notes","cards","weak","wrong","new","random"]},
                "paths":{"type":"array","items":{"type":"string"},"description":"文档路径，省略或空数组沿用引用范围"},
                "cardIds":{"type":"array","items":{"type":"string"},"description":"cards 必填，使用真实卡片 ID"},
                "limit":{"type":"integer","minimum":1,"maximum":200},
                "order":{"type":"string","enum":["default","difficulty","due","weak","random","source","input"],"description":"模式默认、调度难度降序、到期、薄弱、随机、资料顺序或 cardIds 输入顺序"},
                "practiceOnly":{"type":"boolean"}
            }),
            &["mode"],
            false,
            handlers::review,
        ),
        tool(
            "generate_cards",
            "按 scope.headings 多章节或原文行范围生成问答、填空、单词或混合草稿。可追加、补缺或重新生成差异预览，由用户采纳。",
            crate::ai::GenerationSession::request_properties(),
            &["path", "kind"],
            false,
            handlers::generate_sync,
        )
        .with_async(handlers::enter_generation),
        tool(
            "lookup_dictionary",
            "查询内置英汉词典的真实音标、释义、词频与词形变化；讲解生词或整理词表前使用",
            json!({"words":{"type":"array","items":{"type":"string"}}}),
            &["words"],
            false,
            handlers::dictionary_sync,
        )
        .with_async(handlers::lookup_dictionary),
        tool(
            "video_transcript",
            "把 B 站视频链接转成带时间轴的转录（字幕模式）：优先读平台字幕，无字幕时按视频设置转写（本地 Whisper 或 DeepSeek 在线识别）；返回摘要供你自行整理",
            video_schema(),
            &["url"],
            false,
            video_sync,
        )
        .with_async(transcript_tool),
        tool(
            "video_note",
            "把 B 站视频链接整理成结构化笔记并保存到知识库：按内容逻辑重建信息，正文不带时间轴，可按需配关键画面",
            video_schema(),
            &["url"],
            false,
            video_sync,
        )
        .with_async(note_tool),
        tool(
            "video_shot",
            "抽取视频任务里某一秒的画面给你查看：配图前先看这张图，若是转场、黑屏、模糊或与所写内容不符，就换一个秒数再取；返回的 path 可直接写进 Markdown 图片语法",
            json!({"taskId":{"type":"string"},"at":{"type":"number","minimum":0},"reason":{"type":"string"}}),
            &["taskId", "at"],
            false,
            video_sync,
        )
        .with_async(shot_tool),
        tool("video_transcript_read", "按字符偏移分页读取完整视频转录；使用返回的 nextOffset 继续，按需读取避免占满上下文",
            json!({"taskId":{"type":"string"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":12000}}),
            &["taskId", "offset", "limit"], false, video_sync).with_async(read_transcript_tool),
        tool(
            "remember",
            "仅在用户明确要求记住时提出长期记忆建议，由用户保存",
            json!({"content":{"type":"string"}}),
            &["content"],
            false,
            handlers::remember,
        ),
    ]
}

/// 子代理始终可用的只读业务工具；运行时工具（计划、派生）由注册表自行过滤。
pub(super) const CHILD_READ_TOOLS: &[&str] = &[
    "search_notes",
    "read_note",
    "lookup_dictionary",
    "list_cards",
    "get_cards",
    "search_cards",
    "get_card_sources",
];

/// 子代理唯一允许的写工具集合；只有父级显式授予 writeScope 时才出现。
pub(super) const CHILD_WRITE_TOOLS: &[&str] = &[
    "create_note",
    "edit_note",
    "create_word_group",
    "update_word_group",
    "create_card_deck",
    "update_card_deck",
];

/// 子代理工具策略：默认只读，不再依赖调用点维护名字白名单。
///
/// 安全底线：按 ToolSpec.effect 判定——任何写工具必须同时出现在写允许集合里，
/// 新增写工具默认对子代理不可用；Mutate/External（删卡、视频、记忆等）一律不授予。
pub(super) fn child_policy(
    registered: Vec<RegisteredTool>,
    write_scope: &[String],
) -> Vec<RegisteredTool> {
    let writable = !write_scope.is_empty();
    registered
        .into_iter()
        .filter(|tool| match tool.spec.effect {
            ToolEffect::Write => writable && CHILD_WRITE_TOOLS.contains(&tool.spec.name),
            ToolEffect::Read => CHILD_READ_TOOLS.contains(&tool.spec.name),
            ToolEffect::Mutate | ToolEffect::External => false,
        })
        .collect()
}

/// 单词组页对象 Schema：字段与 .qword 契约一一对应，id 由后端生成。
fn word_group_entries_schema() -> Value {
    json!({
        "type":"array",
        "minItems":1,
        "maxItems":50,
        "items":{
            "type":"object",
            "properties":{
                "word":{"type":"string"},
                "phonetic":{"type":"string"},
                "meaning":{"type":"string"},
                "example":{"type":"string"}
            },
            "required":["word"],
            "additionalProperties":false
        }
    })
}

/// 最小 Schema 保持输入明确，执行前另行校验类型、范围及长度。
fn tool(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
    write: bool,
    handler: impl Fn(&ToolContext<'_>, &Value) -> Result<ToolOutcome, CommandError>
        + Send
        + Sync
        + 'static,
) -> RegisteredTool {
    RegisteredTool {
        spec: ToolSpec {
            name,
            description,
            schema: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
            effect: if write {
                ToolEffect::Write
            } else {
                ToolEffect::Read
            },
        },
        handler: Box::new(handler),
        async_handler: None,
    }
}

impl RegisteredTool {
    /// 外部能力使用异步端口，普通文件工具保持同步原子提交。
    fn with_async(mut self, handler: AsyncHandler) -> Self {
        self.async_handler = Some(handler);
        self
    }

    /// 派生数据修改（如删除卡片）不触发笔记编辑器握手，也不产生 change 记录。
    fn with_effect(mut self, effect: ToolEffect) -> Self {
        self.spec.effect = effect;
        self
    }
}

/// 注册项只经 ToolSpec 产出统一声明，模型看到的工具集与可执行工具集同源。
pub(super) fn definitions(tools: &[RegisteredTool]) -> Vec<ToolDefinition> {
    tools.iter().map(|tool| tool.spec.definition()).collect()
}

/// 参数对象只能包含注册字段，所有必填字段必须存在。
pub(super) fn validate(tool: &RegisteredTool, args: &Value) -> Result<(), CommandError> {
    match tool.spec.name {
        learning::RECORD => return learning::validate(args, false),
        learning::QUERY => return learning::validate(args, true),
        _ => {}
    }
    let object = args
        .as_object()
        .ok_or_else(|| CommandError::validation("工具参数必须为完整 JSON 对象"))?;
    let properties = tool.spec.schema["properties"]
        .as_object()
        .expect("注册 Schema 必须有属性");
    if object.keys().any(|k| !properties.contains_key(k)) {
        let known = properties.keys().cloned().collect::<Vec<_>>().join(", ");
        return Err(CommandError::validation(format!(
            "请删除额外字段，仅允许 {known}"
        )));
    }
    for key in tool.spec.schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !object.contains_key(key) {
            return Err(CommandError::validation(format!("请补充必填字段 {key}")));
        }
    }
    if tool.spec.name.starts_with("video_") {
        return validate_video_args(args).map_err(|error| {
            for (key, value) in object {
                if validate_video_args(&json!({(key): value})).is_err() {
                    return CommandError::validation(format!(
                        "请按定义修正视频字段 {key} 的类型或范围"
                    ));
                }
            }
            error
        });
    }
    for (key, value) in object {
        let schema = &properties[key];
        let valid = (schema["type"] == "string" && value.is_string())
            || (schema["type"] == "integer"
                && value.as_i64().is_some_and(|n| {
                    n >= schema["minimum"].as_i64().unwrap_or(0)
                        && n <= schema["maximum"].as_i64().unwrap_or(i64::MAX)
                }))
            || (schema["type"] == "boolean" && value.is_boolean())
            || (schema["type"] == "object" && value.is_object())
            || (schema["type"] == "array"
                && value.as_array().is_some_and(|v| {
                    v.len()
                        <= schema["maxItems"].as_u64().unwrap_or(
                            if tool.spec.name == "start_review" {
                                200
                            } else {
                                50
                            },
                        ) as usize
                        && (v.iter().all(Value::is_string) || v.iter().all(Value::is_object))
                }));
        if !valid
            || schema["enum"]
                .as_array()
                .is_some_and(|values| !values.contains(value))
        {
            let expected = schema["type"].as_str().unwrap_or("已声明的类型");
            let mut hint = format!("字段 {key} 应为 {expected}");
            for constraint in ["minimum", "maximum", "maxItems", "enum"] {
                if let Some(limit) = schema.get(constraint) {
                    hint.push_str(&format!("，{constraint}={limit}"));
                }
            }
            return Err(CommandError::validation(hint));
        }
    }
    Ok(())
}

/// 每个交互块有稳定 UUID，可作为复习与采纳的幂等身份。
pub(super) fn block(kind: &str, content: &str, data: Value) -> AgentMessage {
    AgentMessage {
        id: uuid::Uuid::now_v7().to_string(),
        role: "assistant".into(),
        kind: kind.into(),
        content: content.into(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// strict 的每个属性均声明为必填，历史调用仍可省略空数组或未用的筛选条件。
    fn learning_schema_and_runtime_agree() {
        let tools = registry();
        for tool in tools
            .iter()
            .filter(|t| t.spec.name.ends_with("learning_progress"))
        {
            let schema = &tool.spec.schema;
            let required = schema["required"].as_array().unwrap();
            assert_eq!(schema["additionalProperties"], false);
            for key in schema["properties"].as_object().unwrap().keys() {
                assert!(required.contains(&json!(key)));
            }
            if tool.spec.name == learning::QUERY {
                validate(tool, &json!({"limit":1})).unwrap();
                validate(tool,&json!({"subject":"","topic":"","days":null,"limit":10,"offset":0,"include":[]})).unwrap();
                for args in [
                    json!({"include":["秘密"]}),
                    json!({"days":0}),
                    json!({"limit":21}),
                    json!({"offset":-1}),
                ] {
                    let error = validate(tool, &args).unwrap_err();
                    assert_eq!(error.code, "LEARNING_INVALID_FIELD");
                    assert!(!error.message.contains("秘密"));
                }
                continue;
            }
            let empty = json!({"subject":"课程","topic":"概括","covered":[],"evidence":[],"corrections":[],"difficulties":[],"nextSteps":[]});
            assert_eq!(
                validate(tool, &empty).unwrap_err().code,
                "LEARNING_EMPTY_CONTENT"
            );
            for key in &learning::REQUIRED[2..] {
                let mut args = empty.clone();
                args[*key] = json!(["内容"]);
                validate(tool, &args).unwrap();
                for value in [
                    json!(null),
                    json!([" "]),
                    json!(["秘密", 3]),
                    json!(["字".repeat(301)]),
                    json!(vec!["字"; 17]),
                ] {
                    args[*key] = value;
                    let error = validate(tool, &args).unwrap_err();
                    assert_eq!(error.code, "LEARNING_INVALID_FIELD");
                    assert!(error.message.contains(*key) && !error.message.contains("秘密"));
                }
            }
            for (key, max) in [("subject", 80), ("topic", 200)] {
                for value in [json!(" "), json!("字".repeat(max + 1)), json!(3)] {
                    let mut args = empty.clone();
                    args[key] = value;
                    let error = validate(tool, &args).unwrap_err();
                    assert_eq!(error.code, "LEARNING_INVALID_FIELD");
                    assert!(error.message.contains(key));
                }
            }
        }
    }

    #[test]
    /// 常规错误只回显已注册的字段名和约束。
    fn ordinary_validation_names_only_registered_fields() {
        let read = registry()
            .into_iter()
            .find(|t| t.spec.name == "read_note")
            .unwrap();
        for (args, key) in [
            (json!({}), "path"),
            (json!({"path":"秘密","limit":0}), "limit"),
            (json!({"秘密":"值"}), "path"),
        ] {
            let error = validate(&read, &args).unwrap_err();
            assert!(error.message.contains(key) && !error.message.contains("秘密"));
        }
    }

    #[test]
    /// 学习工具不能接受模型伪造的来源、成绩或文件权限，关闭和子会话均不提供。
    fn learning_tools_are_bound_to_enabled_root() {
        let tools = registry();
        let record = tools
            .iter()
            .find(|t| t.spec.name == "record_learning_progress")
            .unwrap();
        assert!(!record.spec.writes());
        assert!(validate(
            record,
            &json!({"subject":"英语","topic":"时态","covered":["完成时"]})
        )
        .is_ok());
        for key in [
            "sessionId",
            "sourceMessageIds",
            "reviewResults",
            "path",
            "status",
        ] {
            let mut args = json!({"subject":"英语","topic":"时态"});
            args[key] = json!("伪造");
            assert!(validate(record, &args).is_err());
        }
        assert!(tools.iter().any(|t| t.spec.name == "get_learning_progress"));
        for list in [
            child_policy(tools, &[]),
            turn_registry(String::new(), String::new(), false),
        ] {
            assert!(!list
                .iter()
                .any(|t| t.spec.name.ends_with("learning_progress")));
        }
    }

    #[test]
    /// 画面工具必须注册且必填 taskId 与 at，否则模型只能盲配图。
    fn video_shot_tool_is_registered() {
        let tool = registry()
            .into_iter()
            .find(|tool| tool.spec.name == "video_shot")
            .expect("video_shot 必须注册");
        assert_eq!(tool.spec.schema["required"], json!(["taskId", "at"]));
        assert!(tool.async_handler.is_some());
        assert!(validate(&tool, &json!({"taskId":"t","at":12.5})).is_ok());
        assert!(validate(&tool, &json!({"taskId":"t"})).is_err());
        assert!(validate(&tool, &json!({"taskId":"t","at":"12"})).is_err());
    }

    #[test]
    /// 文本结果保持字符串，带图结果用内容块数组，图片按 data URL 发送。
    fn tool_message_carries_images_as_content_blocks() {
        let value = json!({"path": "shot.jpg"});
        assert!(tool_message("c1", &value, &[])["content"].is_string());
        let message = tool_message(
            "c1",
            &value,
            &[ToolImage {
                mime: "image/jpeg".into(),
                data_base64: "AAA".into(),
            }],
        );
        assert_eq!(message["content"][0]["type"], "text");
        assert_eq!(
            message["content"][1]["image_url"]["url"],
            "data:image/jpeg;base64,AAA"
        );
    }

    /// 内置助手在卡片工具校验前还会检查顶层类型，确保两种来源写法都能通过两层校验。
    #[test]
    fn card_read_and_relation_patch_pass_both_validators() {
        let tools = registry();
        for (name, args) in [
            (
                "list_cards",
                json!({"compact":true,"include":["content","rubric","detail","source"]}),
            ),
            (
                "get_cards",
                json!({"cardIds":["c"],"include":["sourceExcerpt"]}),
            ),
            (
                "search_cards",
                json!({"query":"题","compact":true,"include":["source","sourceExcerpt"]}),
            ),
            (
                "update_card",
                json!({"path":"a.md","cardId":"c","expectedRevision":1,"source":{"relation":"unknown"}}),
            ),
            (
                "update_card",
                json!({"path":"a.md","cardId":"c","expectedRevision":1,"source":{"startLine":2,"endLine":2,"relation":"direct"}}),
            ),
            (
                "batch_edit_cards",
                json!({"path":"a.md","expectedRevision":1,"operations":[{"action":"update","cardId":"c","source":{"relation":"derived"}}]}),
            ),
        ] {
            let tool = tools.iter().find(|tool| tool.spec.name == name).unwrap();
            validate(tool, &args).unwrap();
            crate::services::card_tools::checked(name, &args).unwrap();
        }
    }

    #[test]
    /// 独立卡组创建与更新工具已注册且进入子代理授权写白名单。
    fn card_deck_tools_are_registered_and_validated() {
        let create = registry()
            .into_iter()
            .find(|tool| tool.spec.name == "create_card_deck")
            .expect("create_card_deck 必须注册");
        assert!(create.async_handler.is_some());
        assert!(validate(
            &create,
            &json!({"path":"面试/并发.qdeck","cards":[{"kind":"qa","front":"Q","back":"A"}]})
        )
        .is_ok());
        assert!(CHILD_WRITE_TOOLS.contains(&"create_card_deck"));
        assert!(CHILD_WRITE_TOOLS.contains(&"update_card_deck"));
    }
}
