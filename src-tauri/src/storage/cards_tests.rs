//! 卡片存储的落盘与生命周期测试。

use super::super::testutil;
use super::*;

/// 创建测试卡片输入。
fn test_card(note_path: &str, kind: &str) -> CardInput {
    CardInput {
        id: None,
        note_path: note_path.to_string(),
        source_ref: None,
        source: None,
        kind: kind.to_string(),
        front: "问题".to_string(),
        back: "答案".to_string(),
        detail: None,
        example: None,
        aliases: Vec::new(),
        rubric: Vec::new(),
    }
}

#[tokio::test]
/// 保存卡片会落盘镜像文件并可重新加载。
async fn save_card_persists_mirror_file() {
    let (storage, _config, vault) = testutil::test_storage().await;
    let saved = storage
        .save_card(test_card("测试/笔记.md", "qa"))
        .await
        .expect("保存卡片失败");
    assert_eq!(saved.position, 0);
    let mirror = vault.path().join(".quailcard/测试/笔记.json");
    assert!(mirror.is_file(), "镜像卡片文件应已写入");
    let cards = storage
        .list_note_cards("测试/笔记.md")
        .await
        .expect("查询卡片失败");
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].id, saved.id);
    assert_eq!(cards[0].scheduler_phase, "new");
    // 换一个存储实例模拟重启：数据必须能从磁盘恢复。
    let reopened = Storage::open(_config.path()).expect("重开存储失败");
    reopened
        .open_vault(vault.path(), &[])
        .await
        .expect("重开 Vault 失败");
    let reloaded = reopened
        .list_note_cards("测试/笔记.md")
        .await
        .expect("重载卡片失败");
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].id, saved.id);
}

#[tokio::test]
/// 普通删除保留镜像与身份，只有明确清空回收站卡片才移除空镜像。
async fn delete_card_keeps_mirror_until_purged() {
    let (storage, _config, vault) = testutil::test_storage().await;
    std::fs::create_dir_all(vault.path().join("测试")).unwrap();
    std::fs::write(vault.path().join("测试/笔记.md"), "正文").unwrap();
    let saved = storage
        .save_card(test_card("测试/笔记.md", "qa"))
        .await
        .expect("保存卡片失败");
    storage.delete_card(&saved.id).await.expect("删除卡片失败");
    let mirror = vault.path().join(".quailcard/测试/笔记.json");
    assert!(mirror.is_file(), "回收站仍需保存卡片与复习历史");
    assert!(storage
        .list_note_cards("测试/笔记.md")
        .await
        .unwrap()
        .is_empty());
    storage
        .card_tool(
            "delete_card",
            &serde_json::json!({
                "path":"测试/笔记.md", "cardId":saved.id, "mode":"permanent", "confirmDelete":true
            }),
            &[],
        )
        .unwrap();
    assert!(!mirror.exists(), "清空最后一张卡片时应移除空镜像");
    // 旧窗口即使持有删除前的正确版本，也不能把已清空的身份重新写回。
    let mut stale = test_card("测试/笔记.md", "qa");
    stale.id = Some(saved.id);
    let error = storage
        .save_card_with_revision(stale, Some(saved.revision))
        .await
        .unwrap_err();
    assert_eq!(error.code, "CARD_NOT_FOUND");
    assert!(!mirror.exists(), "拒绝失效编辑时不能重建镜像");
    assert!(storage
        .list_note_cards("测试/笔记.md")
        .await
        .expect("查询卡片失败")
        .is_empty());
}

#[tokio::test]
/// 重命名笔记后镜像文件随路径移动且卡片可查。
async fn rename_note_moves_mirror_files() {
    let (storage, _config, vault) = testutil::test_storage().await;
    storage
        .save_card(test_card("旧/笔记.md", "qa"))
        .await
        .expect("保存卡片失败");
    storage
        .rename_note_paths("旧/笔记.md", "新/笔记.md")
        .await
        .expect("重命名失败");
    assert!(vault.path().join(".quailcard/新/笔记.json").is_file());
    assert!(!vault.path().join(".quailcard/旧/笔记.json").exists());
    assert_eq!(
        storage
            .list_note_cards("新/笔记.md")
            .await
            .expect("查询卡片失败")
            .len(),
        1
    );
    let reopened = Storage::open(_config.path()).expect("重开存储失败");
    reopened
        .open_vault(vault.path(), &[])
        .await
        .expect("重开 Vault 失败");
    assert_eq!(
        reopened
            .list_note_cards("新/笔记.md")
            .await
            .expect("查询失败")
            .len(),
        1
    );
    assert!(reopened
        .list_note_cards("旧/笔记.md")
        .await
        .expect("查询失败")
        .is_empty());
}

#[tokio::test]
/// 来源往返持久化，普通编辑未传来源时保留旧数据。
async fn source_survives_save_edit_and_reload() {
    let (storage, config, vault) = testutil::test_storage().await;
    let mut input = test_card("测试/笔记.md", "qa");
    input.source_ref = Some("旧来源".into());
    input.source = Some(crate::models::CardSource {
        from: 12,
        to: 14,
        excerpt: "答案".into(),
        prefix: "前文".into(),
        suffix: "后文".into(),
        ..Default::default()
    });
    let saved = storage.save_card(input).await.expect("保存失败");
    let mut edit = test_card("测试/笔记.md", "qa");
    edit.id = Some(saved.id);
    edit.front = "修改问题".into();
    storage
        .save_card_with_revision(edit, Some(saved.revision))
        .await
        .expect("编辑失败");
    let reopened = Storage::open(config.path()).expect("重开存储失败");
    reopened
        .open_vault(vault.path(), &[])
        .await
        .expect("重开失败");
    let cards = reopened
        .list_note_cards("测试/笔记.md")
        .await
        .expect("读取失败");
    assert_eq!(cards[0].source_ref, "旧来源");
    assert_eq!(
        cards[0].source.as_ref().expect("来源应保留").excerpt,
        "答案"
    );
    assert_eq!(cards[0].source.as_ref().expect("来源应保留").from, 12);
}

#[tokio::test]
/// 编辑窗口持有的单卡快照在 Agent 改题后失效，拒绝写入时缓存和镜像均保持新题。
async fn stale_editor_cannot_overwrite_agent_edit() {
    let (storage, _config, vault) = testutil::test_storage().await;
    let path = "笔记.md";
    std::fs::write(vault.path().join(path), "正文").unwrap();
    storage.save_card(test_card(path, "qa")).await.unwrap();
    let snapshot = storage.list_note_cards(path).await.unwrap().remove(0);
    let mut draft = test_card(path, "qa");
    draft.id = Some(snapshot.id.clone());
    storage
        .card_tool(
            "update_card",
            &serde_json::json!({
                "path": path, "cardId": snapshot.id, "expectedRevision": snapshot.revision,
                "front": "新题"
            }),
            &[],
        )
        .unwrap();
    let mirror = vault.path().join(".quailcard/笔记.json");
    let saved = std::fs::read(&mirror).unwrap();
    for revision in [None, Some(snapshot.revision)] {
        let error = storage
            .save_card_with_revision(draft.clone(), revision)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CARD_REVISION_CONFLICT");
    }
    let latest = storage.list_note_cards(path).await.unwrap().remove(0);
    assert_eq!(latest.front, "新题");
    draft.note_path = "其他.md".into();
    let error = storage
        .save_card_with_revision(draft, Some(latest.revision))
        .await
        .unwrap_err();
    assert_eq!(error.code, "CARD_DOCUMENT_MISMATCH");
    assert_eq!(std::fs::read(mirror).unwrap(), saved);
}

#[tokio::test]
/// 非法卡片类型被校验拒绝。
async fn rejects_invalid_card_kind() {
    let (storage, _config, _vault) = testutil::test_storage().await;
    let error = storage
        .save_card(test_card("测试/笔记.md", "cloze"))
        .await
        .expect_err("非法类型应被拒绝");
    assert_eq!(error.code, "VALIDATION_ERROR");
}
