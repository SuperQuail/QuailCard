//! 真实中立收据的按需加载、确认发送与脱敏回归。
use super::*;
use crate::agent_public_history::{capture, project};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::json;
use std::time::Duration;

/// 构造同一批内多个调用，各自使用本地消息与调用身份配对。
fn fixture(items: Vec<(&str, Value, Value)>) -> (AgentSession, Vec<Value>) {
    let mut session = AgentSession {
        id: uuid::Uuid::now_v7().to_string(),
        ..Default::default()
    };
    let mut message = AgentMessage {
        kind: "exchange".into(),
        id: uuid::Uuid::now_v7().to_string(),
        ..Default::default()
    };
    let mut calls = Vec::new();
    let mut results = Vec::new();
    let mut history = Vec::new();
    for (i, (name, input, output)) in items.into_iter().enumerate() {
        let id = format!("provider-{i}");
        let mut call = capture::call(&id, name, &input);
        let receipt = json!({"role":"tool","tool_call_id":id,"content":output.to_string()});
        history.push(capture::complete(
            &mut call,
            &message.id,
            Duration::from_millis(17),
            receipt.clone(),
        ));
        calls.push(call);
        results.push(receipt);
    }
    message.data =
        json!({"calls":calls,"results":results,"assistant":{"replay":"private-protocol"}});
    session.messages.push(message);
    (session, history)
}

/// 生产投影提供的身份必须能还原到同一条业务记录。
fn row(session: &AgentSession, index: usize) -> Value {
    project(session.clone()).messages[0].data["rows"][index].clone()
}

#[test]
/// 轮询不传正文，按需取回失败参数、可修正提示与同名调用的差异。
fn errors_and_previous_inputs_survive_reload() {
    let (mut session, history) = fixture(vec![
        (
            "record_learning_progress",
            json!({"subject":"Java","topic":"之前的主题"}),
            json!({"ok":false,"error":{"code":"LEARNING_EMPTY_CONTENT","message":"请填写观察"}}),
        ),
        (
            "record_learning_progress",
            json!({"topic":"语言特点","difficulties":["支持网络编程"]}),
            json!({"ok":false,"error":{"code":"LEARNING_INVALID_FIELD","message":"subject 必填"}}),
        ),
    ]);
    assert!(capture::attempting(&mut session));
    capture::delivered(&mut session, &history);
    session.messages[0].data["results"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let restored =
        serde_json::from_slice::<AgentSession>(&serde_json::to_vec(&session).unwrap()).unwrap();
    let public = row(&restored, 1);
    assert_eq!(public["traceSessionId"], restored.id);
    assert_eq!(public["errorCode"], "LEARNING_INVALID_FIELD");
    assert_eq!(public["durationMs"], 17);
    assert!(!public.to_string().contains("网络编程"));
    let detail = inspect(&restored, public["id"].as_str().unwrap()).unwrap();
    assert_eq!(detail.delivery, ToolDelivery::Sent);
    assert_eq!(detail.result, detail.sent);
    assert_eq!(detail.result_chars, detail.sent_chars);
    assert_eq!(detail.result.unwrap()["error"]["message"], "subject 必填");
    assert_eq!(detail.previous_arguments.unwrap()["topic"], "之前的主题");
    assert_eq!(detail.arguments.unwrap()["difficulties"][0], "支持网络编程");
}

#[test]
/// 压缩摘录单列，移除的结果、失联请求和未发送状态互不冒充。
fn compression_and_delivery_are_from_the_next_request() {
    let (mut session, mut history) = fixture(vec![
        (
            "read_note",
            json!({"path":"demo.md"}),
            json!({"ok":true,"result":{"text":"课文".repeat(450)}}),
        ),
        (
            "search_notes",
            json!({"query":"答题"}),
            json!({"ok":true,"result":{"count":2}}),
        ),
    ]);
    let id = row(&session, 0)["id"].as_str().unwrap().to_string();
    assert_eq!(
        inspect(&session, &id).unwrap().delivery,
        ToolDelivery::Pending
    );
    let mut cancelled = session.clone();
    capture::close(&mut cancelled);
    assert_eq!(
        inspect(&cancelled, &id).unwrap().delivery,
        ToolDelivery::NotSent
    );
    let compressed = json!({"ok":true,"compressed":true,"excerpt":"仅保留首尾","hint":"分段重读"});
    history[0]["content"] = json!(compressed.to_string());
    history.pop();
    assert!(capture::attempting(&mut session));
    assert_eq!(
        inspect(&session, &id).unwrap().delivery,
        ToolDelivery::Unknown
    );
    capture::delivered(&mut session, &history);
    let info = inspect(&session, &id).unwrap();
    assert_eq!(info.delivery, ToolDelivery::Compressed);
    assert_eq!(info.sent.unwrap(), compressed);
    assert!(info.sent_chars < info.result_chars);
    assert_eq!(row(&session, 1)["delivery"], "omitted");
    assert!(!capture::attempting(&mut session));
}

#[test]
/// 历史中的未知字段和畸形调用身份不得将协议或凭据带进 DTO。
fn redacts_both_sides_and_rejects_swapped_identity() {
    let input = json!({"query":"语法", "page":{"apiKey":"private-value","Authorization":"private-value"}, "nested":[{"cookie":"private-value"}],"url":"https://example.invalid/doc?sig=private-value"});
    let (mut session, history) = fixture(vec![(
        "search_notes",
        input,
        json!({"ok":true,"result":{"content":"Authorization: Bearer private-value\n正文\n密码：private-value","access_token":"private-value","reasoning":"private-value"}}),
    )]);
    let row_id = row(&session, 0)["id"].as_str().unwrap().to_owned();
    assert!(capture::attempting(&mut session));
    capture::delivered(&mut session, &history);
    let detail = serde_json::to_string(&inspect(&session, &row_id).unwrap()).unwrap();
    for forbidden in ["private-value", "private-protocol", "provider-0", "?sig="] {
        assert!(!detail.contains(forbidden));
    }
    assert!(detail.contains("语法") && detail.contains("正文"));
    assert!(inspect(&session, &format!("{row_id}0")).is_err());
    let broken = session.messages[0].data["results"][0].clone();
    session.messages[0].data["results"]
        .as_array_mut()
        .unwrap()
        .push(broken);
    assert!(inspect(&session, &row_id).is_err());
    assert!(row(&session, 0).get("traceSessionId").is_none());
}

#[test]
/// 隐私字段、正文中的多行凭据和超长 UTF-8 文本都必须经过展示边界，两列分别处理。
fn safety_removes_multiline_material_and_limits_the_display_copy() {
    let input = json!({"mySecretKey":"private-value", "笔记密码":"private-value", "content":"保留前文\n-----BEGIN PRIVATE KEY-----\nprivate-value\n-----END PRIVATE KEY-----\n保留后文"});
    let (value, truncated) = super::safety::clean(&input);
    assert!(!truncated);
    assert!(!value.to_string().contains("private-value"));
    assert!(value["content"].as_str().unwrap().contains("保留后文"));
    let huge = "课文".repeat(130_000);
    let (value, truncated) = super::safety::clean(&json!({"正文":huge}));
    assert!(truncated);
    assert!(value["正文"].as_str().unwrap().ends_with("[已截断]"));
    assert!(value["正文"].as_str().unwrap().len() < huge.len());
}

#[test]
/// 旧记录只使用原本已保存的安全字段，不推测曾否实际请求模型。
fn legacy_arguments_are_partial() {
    let (mut session, _) = fixture(vec![(
        "read_note",
        json!({"path":"a.md","offset":2}),
        json!({"ok":true,"result":{"lines":[{"text":"历史正文"}]}}),
    )]);
    let call = &mut session.messages[0].data["calls"][0];
    call.as_object_mut().unwrap().remove("inspection");
    let detail = inspect(&session, row(&session, 0)["id"].as_str().unwrap()).unwrap();
    assert!(detail.partial_arguments);
    assert_eq!(detail.arguments, Some(json!({"offset":2})));
    assert_eq!(detail.delivery, ToolDelivery::Unknown);
    assert!(detail.sent.is_none());
    assert!(detail.result.unwrap().to_string().contains("历史正文"));
}

#[test]
/// 预览只来自应用生成的受限 JPEG，源图与签名链接不落盘。
fn image_preview_is_bounded_and_not_persisted() {
    let (mut session, mut history) = fixture(vec![(
        "video_shot",
        json!({"at":45}),
        json!({"ok":true,"result":{"at":45}}),
    )]);
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(18, 12)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let encoded = STANDARD.encode(png.into_inner());
    let m = &mut session.messages[0];
    capture::pictures(
        &mut m.data["calls"][0],
        &session.id,
        &m.id,
        0,
        [encoded.as_str()].into_iter(),
    );
    m.data["results"][0]["imageCount"] = json!(1);
    history[0]["content"] = json!([{"type":"text","text":history[0]["content"]},{"type":"image_url","image_url":{"url":format!("data:image/png;base64,{encoded}")}}]);
    assert!(capture::attempting(&mut session));
    capture::delivered(&mut session, &history);
    let detail = inspect(&session, row(&session, 0)["id"].as_str().unwrap()).unwrap();
    assert_eq!(detail.image_count, 1);
    assert_eq!(detail.sent_image_count, 1);
    assert!(detail.thumbnails[0].starts_with("data:image/jpeg;base64,"));
    let disk = serde_json::to_string(&session).unwrap();
    assert!(!disk.contains(&encoded) && !disk.contains("data:image"));
}
