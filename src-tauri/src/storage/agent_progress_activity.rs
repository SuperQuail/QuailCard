//! 从授权范围内的公开消息恢复课堂。只保存本次依据的 ID，不持久化课堂副本。
use super::{AgentMessage, AgentSession, CommandError};
use std::collections::BTreeSet;

pub(super) struct Activity<'a> {
    pub user: &'a AgentMessage,
    pub sources: Vec<String>,
    pub opening: bool,
    pub answer: Option<&'a AgentMessage>,
    pub notes: Vec<String>,
}

/// 不向调用方返回会话或请求标识。
pub(super) fn mismatch() -> CommandError {
    CommandError::new(
        "LEARNING_REQUEST_MISMATCH",
        "仅可记录主会话最新用户请求，请停止本次写入",
    )
}

/// 缺证据时不引导模型补造文本或来源字段。
fn missing() -> CommandError {
    CommandError::new(
        "LEARNING_SOURCE_MISSING",
        "当前学习活动没有可核实的提问、讲解请求、作答或纠正，请跳过记录，不要补造依据",
    )
}

/// 只接受服务保存的用户文本，历史消息可没有 source 标签。
fn human(m: &AgentMessage) -> bool {
    m.role == "user"
        && m.kind == "text"
        && (m.data["source"].is_null() || m.data["source"] == "human")
}

/// 教学意图只从公开消息判断，不接收工具自报的主题。
fn any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

/// 明确停止、非学习操作及敏感信息会关闭本轮关联，不按主题名称判断。
fn stop(text: &str) -> bool {
    let first = [
        "停止",
        "暂停",
        "不学",
        "不练",
        "不考",
        "别考",
        "不答",
        "不想学",
        "到这里",
        "到这儿",
        "到此为止",
        "先结束",
        "结束学习",
        "结束练习",
        "下课",
        "休息",
        "不用讲",
        "别讲",
        "先不学",
        "先不练",
        "先不考",
        "今天先到",
        "先到这里",
        "stop quiz",
        "stop studying",
    ];
    first.iter().any(|s| text.starts_with(s))
        || any(
            text,
            &[
                "别记录",
                "不要记录",
                "别记住",
                "不要记住",
                "不要保存",
                "不再练习",
                "不再学习",
                "先暂停",
                "结束这次练习",
                "我的密码",
                "我的手机号",
                "api key",
                "密钥是",
                "创建笔记",
                "删除笔记",
                "生成卡片",
            ],
        )
        || matches!(
            text,
            "停" | "结束"
                | "算了"
                | "stop"
                | "bye"
                | "再见"
                | "谢谢"
                | "你好"
                | "晚安"
                | "下次再说"
        )
}

/// 切换时应建立新的独立教学请求，不携带上一题的答题依据。
fn switched(text: &str) -> bool {
    any(
        text,
        &[
            "换题",
            "换个题",
            "换一道",
            "换一题",
            "换科",
            "换学科",
            "换个话题",
            "换话题",
            "换主题",
            "换个主题",
            "换资料",
            "换成",
            "换到",
            "切换",
            "改学",
            "现在学",
            "接下来学",
            "换个科目",
            "换门",
            "换个知识点",
            "换知识点",
            "new topic",
            "switch to",
        ],
    )
}

/// 首轮看教学意图，不把出现学科名、用户选中了资料或助手自称讲过当成证据。
fn opening(text: &str) -> bool {
    any(
        text,
        &[
            "讲解",
            "讲讲",
            "讲一下",
            "解释一下",
            "帮我解释",
            "练习",
            "复习",
            "怎么解",
            "怎么理解",
            "如何理解",
            "教我",
            "推导",
            "举例",
            "例题",
            "解题",
            "背诵",
            "背题",
            "带我背",
            "听写",
            "考我",
            "考考",
            "测验",
            "出题",
            "出一道",
            "出一题",
            "道题",
            "选择题",
            "做题",
            "提问我",
            "向我提问",
            "抽查",
            "小测",
            "刷题",
            "带我学",
            "我想学",
            "我要学",
            "explain ",
            "teach me",
            "quiz me",
            "test me",
            "help me study",
            "help me review",
        ],
    ) || [
        "学习",
        "解释",
        "什么是",
        "复述一下",
        "what is ",
        "how does ",
    ]
    .iter()
    .any(|s| text.starts_with(s))
        || text.ends_with("是什么")
}

/// 未明确说“学习”时，上一轮有可辨认的练习题也可以成为候选。必须等真人作答后才允许入库。
fn exercise(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let options = any(&text, &["a.", "a、", "a)", "a：", "a．"])
        && any(&text, &["b.", "b、", "b)", "b：", "b．"]);
    let numbered = text
        .split_once('第')
        .and_then(|(_, tail)| tail.split_once('题'))
        .is_some_and(|(n, _)| {
            let number = n.trim();
            !number.is_empty()
                && number
                    .chars()
                    .all(|c| c.is_ascii_digit() || "一二三四五六七八九十百".contains(c))
        });
    options
        || (numbered && prompt(&text))
        || any(
            &text,
            &[
                "请复述",
                "请作答",
                "无提示复述",
                "默写下面",
                "请填空",
                "quiz question",
                "choose the correct",
            ],
        )
}

/// 已有课堂内，提示可以是问句、选项、纠正或只给一半的线索。无需与工具主题逐字一致。
fn prompt(text: &str) -> bool {
    any(
        text,
        &[
            "？",
            "?",
            "请回答",
            "请作答",
            "请选择",
            "请选",
            "选出",
            "填空",
            "复述",
            "用自己的话",
            "请说出",
            "请写出",
            "背一下",
            "下一题",
            "第一题",
            "a.",
            "a、",
            "a)",
            "your answer",
            "提示",
            "想想",
            "想一想",
            "还差",
            "再试",
            "答案",
            "正确",
            "答对",
            "答错",
            "纠正",
            "hint:",
            "try again",
        ],
    )
}

/// 只有已经建立的学习活动可接收简答与复述。询问新事务或寒暄不能作为开放式回答。
fn response(text: &str, prior: &str) -> bool {
    if any(
        text,
        &[
            "下一题",
            "继续练",
            "再来一题",
            "再出一题",
            "再讲",
            "没听懂",
            "没理解",
            "怎么来的",
            "哪里错",
            "说错",
            "答错",
            "纠正",
            "应该是",
            "我改选",
            "我复述",
            "我的理解",
            "我的答案",
            "正确答案",
        ],
    ) || matches!(
        text,
        "继续" | "再来" | "再来一道" | "再说一遍" | "不对" | "为什么" | "next" | "next question"
    ) {
        return true;
    }
    if !prompt(prior) {
        return false;
    }
    if matches!(
        text,
        "不会"
            | "我不会"
            | "不知道"
            | "我不知道"
            | "想不起来"
            | "想不起来了"
            | "忘了"
            | "我忘了"
            | "记不清"
            | "不记得"
            | "记不住"
            | "记不住了"
            | "不确定"
            | "对"
            | "错"
            | "是"
            | "否"
            | "true"
            | "false"
            | "yes"
            | "no"
            | "i don't know"
            | "i forgot"
    ) || text.starts_with("我选")
        || text.starts_with("答案是")
    {
        return true;
    }
    let choice = text.trim_start_matches('选');
    if choice
        .chars()
        .any(|c| matches!(c, 'a'..='h' | 'ａ'..='ｈ' | 'Ａ'..='Ｈ'))
        && choice.chars().count() <= 15
        && choice
            .chars()
            .all(|c| matches!(c, 'a'..='h' | 'ａ'..='ｈ' | 'Ａ'..='Ｈ' | ',' | ' ' | '、' | '，'))
        || choice.parse::<f64>().is_ok_and(f64::is_finite)
    {
        return true;
    }
    if matches!(
        text,
        "好" | "好的" | "嗯" | "行" | "哈哈" | "ok" | "收到" | "知道了" | "明白了"
    ) || any(
        text,
        &[
            "帮我",
            "请帮",
            "给我",
            "闲聊",
            "聊聊",
            "聊天",
            "天气如何",
            "今天天气",
            "吃饭",
            "累了",
            "无聊",
            "好看",
            "晚安",
            "早安",
            "哈哈",
            "吃什么",
            "讲个笑话",
        ],
    ) {
        return false;
    }
    // 选择题要求明确的选项或解释。开放题允许没有固定前缀的自由陈述和列举。
    let closed = any(
        prior,
        &[
            "请选择",
            "选哪",
            "选项",
            "a.",
            "a、",
            "a)",
            "还是 b",
            "choose ",
        ],
    );
    (!closed
        && text.chars().count() >= 2
        && any(
            prior,
            &[
                "？",
                "?",
                "复述",
                "用自己的话",
                "请说出",
                "请写出",
                "背一下",
                "填空",
                "请回答",
                "请作答",
                "再试",
            ],
        ))
        || any(
            text,
            &[
                "因为",
                "所以",
                "是指",
                "等于",
                "即为",
                "我认为",
                "我觉得是",
                "意思是",
            ],
        )
}

/// 标点与大小写不改变短答含义，原文只在调用栈中使用。
fn normalized(text: &str) -> String {
    text.trim()
        .trim_end_matches(['。', '！', '？', '?', '!', '.', '，', ','])
        .trim()
        .to_ascii_lowercase()
}

/// 最新请求必须唯一，跨授权游标、资料切换、非人类消息或中断的对话均不能借用更早的课堂。
pub(super) fn derive<'a>(
    session: &'a AgentSession,
    request: &str,
    boundary: Option<&String>,
) -> Result<Activity<'a>, CommandError> {
    let all = &session.messages;
    if session.parent_session_id.is_some() || request.trim().is_empty() {
        return Err(mismatch());
    }
    let latest = all
        .iter()
        .rposition(|m| m.role == "user" && m.kind == "text")
        .ok_or_else(missing)?;
    let current = &all[latest];
    if !human(current)
        || current.data["requestId"] != request
        || all[..latest]
            .iter()
            .any(|m| m.role == "user" && m.data["requestId"] == request)
    {
        return Err(mismatch());
    }
    let mut start = session.scope_start();
    if let Some(marker) = boundary {
        let prior = all
            .iter()
            .rposition(|m| human(m) && super::hash(&m.id) == *marker)
            .ok_or_else(missing)?;
        start = start.max(prior + 1);
    }
    let messages = &all[start..];
    let mut turns = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == "user" && m.kind == "text")
        .peekable();
    let mut anchor = None;
    let mut previous = None;
    let mut previous_reply: Option<&AgentMessage> = None;
    let mut notes = Vec::new();
    let mut ids = BTreeSet::new();
    while let Some((index, user)) = turns.next() {
        let end = turns.peek().map_or(messages.len(), |(i, _)| *i);
        let tail = &messages[index + 1..end];
        let text = normalized(&user.content);
        let reply = tail.iter().rev().find(|m| {
            m.role == "assistant"
                && m.kind == "text"
                && !m.content.trim().is_empty()
                && !m.id.trim().is_empty()
                && (m.data["requestId"].is_null() || m.data["requestId"] == user.data["requestId"])
        });
        let start_new = opening(&text);
        let valid = human(user)
            && !user.id.trim().is_empty()
            && !text.is_empty()
            && !stop(&text)
            && user.data["requestId"]
                .as_str()
                .is_some_and(|r| !r.trim().is_empty() && ids.insert(r));
        let mut material = super::materials(session, tail).map_err(|_| missing())?;
        let changed = material != notes && material.len() > session.selected_paths.len();
        let continuation = anchor.is_some()
            && !start_new
            && !switched(&text)
            && !changed
            && previous_reply.is_some_and(|p| response(&text, &p.content.to_ascii_lowercase()));
        if !valid || (!start_new && !continuation) {
            // 仅公开、已完成的上轮提问能开启候选。当前这一轮不能用助手自己生成的题干证明自己。
            let question =
                reply.filter(|m| valid && !std::ptr::eq(user, current) && exercise(&m.content));
            anchor = question.map(|_| user);
            previous = anchor;
            previous_reply = question;
            notes = if question.is_some() {
                material
            } else {
                Vec::new()
            };
            continue;
        }
        if !continuation {
            anchor = Some(user);
            previous = None;
            previous_reply = None;
        } else if material.len() == session.selected_paths.len() {
            material = notes;
        }
        notes = material;
        if std::ptr::eq(user, current) {
            let mut sources = Vec::new();
            for m in [anchor, previous, previous_reply, Some(user), reply]
                .into_iter()
                .flatten()
            {
                if !sources.contains(&m.id) {
                    sources.push(m.id.clone());
                }
            }
            return Ok(Activity {
                user,
                sources,
                opening: start_new && !continuation,
                answer: reply,
                notes,
            });
        }
        previous = Some(user);
        previous_reply = reply;
    }
    Err(missing())
}
