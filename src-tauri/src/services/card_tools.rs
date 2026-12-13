//! 内置 Agent 和 MCP 使用同一份卡片工具契约。受信任的桌面面板也经过相同校验。
use crate::{
    ai::tools::spec::{ToolEffect, ToolSpec},
    error::CommandError,
    models::CardSource,
};
use serde_json::{json, Value};

#[cfg(test)]
mod tests;

/// 两个注册表均以函数指针工作，宏只负责绑定固定名称，运行时不能注入路由。
macro_rules! card_tool_names {
    ($register:ident) => {
        $register!(
            list_cards,
            get_cards,
            search_cards,
            get_card_sources,
            get_review_stats,
            get_review_history,
            batch_edit_cards,
            update_card,
            create_cards,
            set_card_status,
            delete_card,
            undo_card_edit
        )
    };
}
pub(crate) use card_tool_names;

/// 卡片写入使用自己的撤销记录，同时参加编辑器保存握手和完成证据复核。
pub(crate) const CARD_WRITES: &[&str] = &[
    "batch_edit_cards",
    "update_card",
    "create_cards",
    "delete_card",
    "set_card_status",
    "undo_card_edit",
];

/// 用户指定的单篇路径与移动目的地必须全部参与授权检查。
pub(crate) fn requested_paths(args: &Value) -> Vec<&str> {
    let mut paths = Vec::new();
    if let Some(path) = args["path"].as_str() {
        paths.push(path);
    }
    for path in args["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        paths.push(path);
    }
    for op in args["operations"].as_array().into_iter().flatten() {
        if let Some(path) = op["targetPath"].as_str() {
            paths.push(path);
        }
    }
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// 拆卡和维护工具共用标注说明，避免把成功定位误解为逐字摘录。
pub(crate) fn relation_schema() -> Value {
    json!({"type":"string","enum":CardSource::RELATIONS,
        "description":"direct 原题或直接摘录，derived 据原文改写或归纳，extended 有依据的拓展，不确定用 unknown"})
}

/// 新增和拆分共用严格字段集，后端只接受真实行范围，绝不接收自造历史。
fn fields() -> Value {
    json!({
        "kind":{"type":"string","enum":["qa","cloze"]},
        "front":{"type":"string","minLength":1,"maxLength":2000},
        "back":{"type":"string","maxLength":8000},
        "rubric":{"type":"array","items":{"type":"string","maxLength":300},"maxItems":20},
        "detail":{"type":"string","maxLength":8000},
        "source":{"type":"object","properties":{
            "startLine":{"type":"integer","minimum":1},"endLine":{"type":"integer","minimum":1},
            "heading":{"type":"string"},"blockId":{"type":"string","description":"仅填写选区已有且唯一的 Markdown ^id，省略 ^。可留空自动识别"},
            "relation":relation_schema()
        },"required":["startLine","endLine"],"additionalProperties":false}
    })
}

/// 补标和重新定位互斥。仅补标时禁止传入半套行号、标题或其他可能改变选区的字段。
fn patch_fields() -> Value {
    let mut properties = fields();
    properties["source"] = json!({
        "type":"object",
        "description":"更新已有有效的本篇来源时可只传 relation，保留原选区。新建或重选原文必须同时传起止行。",
        "anyOf":[properties["source"], {
            "type":"object","properties":{"relation":relation_schema()},
            "required":["relation"],"additionalProperties":false
        }]
    });
    properties
}

/// 一次最多处理两百个动作，足以在一笔事务内精简一整组面试题。
fn creations() -> Value {
    json!({"type":"array","minItems":1,"maxItems":200,"items":{
        "type":"object","properties":fields(),"required":["kind","front"],"additionalProperties":false
    }})
}

/// 构造操作的联合字段，动作间的互斥与必填条件由存储层按操作再次校验。
fn operations() -> Value {
    let mut properties = patch_fields();
    properties["action"] = json!({"type":"string","enum":["create","update","merge","split","suspend","resume","archive","delete","restore","move","unlink"]});
    for field in ["cardId", "targetCardId", "targetPath"] {
        properties[field] = json!({"type":"string","minLength":1});
    }
    properties["sourceCardIds"] = strings(200);
    properties["cards"] = creations();
    properties["targetRevision"] = revision();
    json!({"type":"array","minItems":1,"maxItems":200,"items":{
        "type":"object","properties":properties,"required":["action"],"additionalProperties":false
    }})
}

/// 版本在 JS 安全整数范围内，避免前端往返精度损失。
fn revision() -> Value {
    json!({"type":"integer","minimum":0,"maximum":9007199254740991u64})
}

/// 数组留空不能隐式扩大到整库，省略字段才采用会话默认值。
fn strings(max: usize) -> Value {
    json!({"type":"array","minItems":1,"maxItems":max,"items":{"type":"string","minLength":1,"maxLength":512}})
}

/// 枚举筛选字段的值域在两端一致。
fn choices(values: &[&str]) -> Value {
    json!({"type":"array","minItems":1,"maxItems":values.len(),"items":{"type":"string","enum":values}})
}

/// 组装工具声明。修改正文必须携带版本，纯追加与状态命令也允许指定版本。
pub(crate) fn spec(name: &'static str) -> ToolSpec {
    let text = json!({"type":"string","minLength":1,"maxLength":512});
    let flag = json!({"type":"boolean"});
    let mut props = json!({});
    let mut required: Vec<&str> = Vec::new();
    let mut effect = ToolEffect::Read;
    let statuses = choices(&["active", "suspended", "archived", "trashed"]);
    let description = match name {
        "list_cards" | "get_cards" | "search_cards" => {
            props = json!({"path":text,"paths":strings(200),"cardIds":strings(500),
                "detailLevel":{"type":"string","enum":["summary","full"]},
                "compact":{"type":"boolean","default":false,"description":"批量审核建议开启。去掉重复字段，保留 cardId、path 和 revision，调度仅在 schedule 内。原文须在 include 中指定 sourceExcerpt。"},
                "includeSource":{"type":"boolean","description":"显式 false 关闭全部来源，优先于 include。"},
                "includeStats":flag,"status":statuses,"statuses":statuses,
                "include":choices(&["content","rubric","detail","source","sourceExcerpt","schedule","statistics"]),
                "kinds":choices(&["qa","ai","vocabulary","cloze"])});
            props["include"]["description"] = json!("按需选字段。source 只给定位，sourceExcerpt 取 source.excerpt，核对原文时再加。未传 include 且 compact=false 的完整查询沿用旧格式。");
            if name == "search_cards" {
                required.push("query");
                props["query"] = text.clone();
                props["fields"] = choices(&["front", "back", "detail", "rubric"]);
                props["mode"] =
                    json!({"type":"string","enum":["keyword","semantic"],"default":"keyword"});
                props["relatedTerms"] = json!({"type":"array","maxItems":8,
                    "items":{"type":"string","minLength":2,"maxLength":128},
                    "description":"仅 semantic 使用。由调用方提供少量具体的概念别名或等价问法，避免宽泛主题词"});
                "在授权范围按路径、题型、状态和字段筛选。默认 keyword 在完整字段中连续匹配 query，默认含正常和暂停卡。semantic 默认仅正常卡，保留原问题为 query，本地按原词、relatedTerms 和字词重合度排序，matchEvidence 给出最强命中。无向量模型或额外网络请求，调用方须结合原文判断是否同考点，不可自动合并"
            } else if name == "get_cards" {
                "按路径或 cardIds 分页取完整卡片。批量审核用 compact=true，核对个别原文时再在 include 中指定 sourceExcerpt"
            } else {
                "分页列卡，完整审核传 detailLevel=full。单篇顶层 revision 用于批量编辑，每项 revision 用于单卡修改。status 可选 active/suspended/archived/trashed，默认只列前两种"
            }
        }
        "get_card_sources" => {
            props = json!({"path":text,"includeExcerpt":flag,"includeUncoveredSections":flag,"includeStaleCards":flag});
            required.push("path");
            "定位 Markdown 卡片原文，检查失效来源和未关联章节。章节有关联不代表全部知识点已覆盖"
        }
        "get_review_stats" | "get_review_history" => {
            props = json!({"paths":strings(200),"cardIds":strings(500),"days":{"type":"integer","minimum":1,"maximum":36500},
                "tzOffsetMinutes":{"type":"integer","minimum":-720,"maximum":840}});
            if name == "get_review_history" {
                props["cardId"] = text.clone();
                props["includeAnswers"] = flag.clone();
                "按时间查询正式复习的评分、题目快照和用时，仅在用户需要分析回答时传 includeAnswers=true"
            } else {
                props["groupBy"] = json!({"type":"string","enum":["card","note","folder","day"]});
                props["sortBy"] =
                    json!({"type":"string","enum":["difficulty","lapses","retention"]});
                "按卡、文档、目录或天查询正式复习统计，支持时间窗口、遗忘和难度排序。调度指标只读"
            }
        }
        _ => {
            effect = ToolEffect::Mutate;
            required.push("path");
            props["path"] = text.clone();
            props["dryRun"] = flag.clone();
            props["expectedRevision"] = revision();
            match name {
                "batch_edit_cards" => {
                    props["operations"] = operations();
                    props["confirmDelete"] = flag.clone();
                    required.extend(["expectedRevision", "operations"]);
                    "原地批量维护卡片。先 list_cards 取整篇 revision，再 dryRun=true 预览。update 可仅传 source.relation 补标，不改选区。merge 保留 targetCardId 并归档 sourceCardIds，split 的 cards 首张沿用 cardId，move 指定 targetPath，可带 targetRevision。delete 需用户明确同意并传 confirmDelete=true，仅进回收站。返回 undoId"
                }
                "create_cards" => {
                    props["cards"] = creations();
                    required.push("cards");
                    "向已有 Markdown 或独立卡组精确追加问答或填空卡，Markdown 可给 source 的起止行号（从 1 开始，含末行）"
                }
                "update_card" => {
                    let mut patch = patch_fields();
                    patch.as_object_mut().unwrap().remove("kind");
                    props
                        .as_object_mut()
                        .unwrap()
                        .extend(patch.as_object().unwrap().clone());
                    props["cardId"] = text.clone();
                    required.extend(["cardId", "expectedRevision"]);
                    "按 cardId 和 revision 修改题干、答案、采分点、解析或来源。只传修改字段，保留复习历史和排期。补标仅传 source.relation。修改 source 必须用单篇 list_cards 顶层 revision 验证原文"
                }
                "set_card_status" => {
                    props["cardIds"] = strings(200);
                    props["status"] =
                        json!({"type":"string","enum":["active","suspended","archived"]});
                    required.extend(["cardIds", "status"]);
                    "设置正常、暂停或归档。仅 active 参与复习，归档默认隐藏。需要暂时停练时优先使用 suspended"
                }
                "delete_card" => {
                    props["cardId"] = text.clone();
                    props["cardIds"] = strings(200);
                    props["mode"] = json!({"type":"string","enum":["trash","restore","archive","unlink","permanent"]});
                    props["confirmDelete"] = flag.clone();
                    "传 cardId 或 cardIds。默认 trash 进回收站，restore 恢复，archive 归档，unlink 解除原文关联。permanent 仅能永久清除已回收项且不可撤销。先用 dryRun 预览，删除必须取得用户明确授权并传 confirmDelete=true"
                }
                "undo_card_edit" => {
                    props["undoId"] = text.clone();
                    required.push("undoId");
                    "按原 path 和 undoId 撤销卡片批次。有后续编辑或复习时拒绝覆盖，dryRun 可预览"
                }
                _ => unreachable!("未注册的卡片操作"),
            }
        }
    };
    if matches!(effect, ToolEffect::Read) {
        props["offset"] = json!({"type":"integer","minimum":0});
        props["limit"] = json!({"type":"integer","minimum":1,"maximum":200});
    }
    ToolSpec {
        name,
        description,
        effect,
        schema: json!({
            "type":"object","properties":props,"required":required,"additionalProperties":false
        }),
    }
}

/// 对外部命令只允许调用注册表中的固定名称，额外参数不能冒充授权。
pub(crate) fn checked(name: &str, args: &Value) -> Result<ToolSpec, CommandError> {
    macro_rules! resolve {
        ($($id:ident),*) => { match name {
            $(stringify!($id) => spec(stringify!($id)),)*
            _ => return Err(CommandError::validation("未知卡片操作")),
        } };
    }
    let tool = card_tool_names!(resolve);
    if !valid(&tool.schema, args) {
        return Err(CommandError::validation(
            "卡片工具参数类型、范围或必填字段不符合定义",
        ));
    }
    Ok(tool)
}

/// 只解释上述声明使用的 Schema 子集，嵌套对象同样封闭，非法值一律不回退为默认操作。
fn valid(schema: &Value, value: &Value) -> bool {
    // 这里只处理由 patch_fields 生成的互斥对象分支，各分支各自封闭字段集。
    if let Some(branches) = schema["anyOf"].as_array() {
        return branches.iter().any(|branch| valid(branch, value));
    }
    if schema["enum"]
        .as_array()
        .is_some_and(|options| !options.contains(value))
    {
        return false;
    }
    let within = |n: i64, low: &str, high: &str| {
        n >= schema[low].as_i64().unwrap_or(i64::MIN)
            && n <= schema[high].as_i64().unwrap_or(i64::MAX)
    };
    match schema["type"].as_str() {
        Some("string") => value.as_str().is_some_and(|s| {
            within(s.chars().count() as i64, "minLength", "maxLength")
                && (schema["minLength"].is_null() || !s.trim().is_empty())
        }),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value
            .as_i64()
            .is_some_and(|n| within(n, "minimum", "maximum")),
        Some("array") => value.as_array().is_some_and(|items| {
            within(items.len() as i64, "minItems", "maxItems")
                && items.iter().all(|item| valid(&schema["items"], item))
        }),
        Some("object") => value.as_object().is_some_and(|map| {
            schema["required"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|key| map.contains_key(key.as_str().unwrap_or("")))
                && map
                    .iter()
                    .all(|(key, v)| valid(&schema["properties"][key], v))
        }),
        _ => false,
    }
}
