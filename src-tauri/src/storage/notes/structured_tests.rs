//! 显式分开扫描和对账，稳定复现两者之间提交事务的时序，不依赖线程调度。

use super::*;
use crate::{
    models::{ReviewRating, SubmitReviewInput},
    storage::testutil,
    vaultfs::VaultState,
};
use serde_json::json;

/// 使用实际复习接口，同时生成调度状态、历史及幂等键。
async fn review(storage: &Storage, id: &str) {
    storage
        .submit_review(SubmitReviewInput {
            card_id: id.into(),
            rating: ReviewRating::Good,
            expected_version: 0,
            idempotency_key: format!("review-{id}"),
        })
        .await
        .unwrap();
}

/// 检查历史本身，防止删除后重新物化出同名的新卡掩盖历史丢失。
fn assert_reviewed(storage: &Storage, path: &str, id: &str) {
    let cards = storage.inner.cards.cards_of(path);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].id, id);
    assert_eq!(cards[0].review.total_reviews, 1);
    assert_eq!(cards[0].history.len(), 1);
    assert_eq!(cards[0].history[0].idempotency_key, format!("review-{id}"));
}

/// 搜索文本与修改时间都必须来自最新文档。
fn assert_index(storage: &Storage, path: &str, needle: &str, mtime: i64) {
    let entry = storage
        .inner
        .notes
        .snapshot()
        .into_iter()
        .find(|entry| entry.path == path)
        .unwrap();
    assert!(entry.search_text.unwrap().contains(needle));
    assert_eq!(entry.mtime, mtime);
}

#[tokio::test]
/// 先扫描空目标，再移动已复习卡。旧扫描与迟到的保存回调都不能删掉目标镜像。
async fn stale_scan_after_move_preserves_reviewed_deck_card() {
    let (storage, config, dir) = testutil::test_storage().await;
    let vault = VaultState::new();
    vault.set_root(dir.path().to_owned()).unwrap();
    let source = "来源.qdeck";
    let target = "目标.qdeck";
    let empty = r#"{"cards":[]}"#;
    vault
        .write_note(
            source,
            r#"{"cards":[{"id":"moved","front":"新题面","back":"答案"}]}"#,
        )
        .unwrap();
    vault.write_note(target, empty).unwrap();
    let snapshot = vault.scan().unwrap();
    storage.open_vault(dir.path(), &snapshot).await.unwrap();
    review(&storage, "moved").await;
    let list = storage
        .card_tool("list_cards", &json!({"path":source}), &[])
        .unwrap();
    let request = json!({"path":source,"expectedRevision":list["revision"],
        "operations":[{"action":"move","cardId":"moved","targetPath":target}]});
    storage
        .card_tool("batch_edit_cards", &request, &[])
        .unwrap();
    let (_, mtime) = vault.read_note(target).unwrap();
    storage.rescan_vault(dir.path(), &snapshot).await.unwrap();
    assert!(storage.inner.cards.cards_of(source).is_empty());
    assert_reviewed(&storage, target, "moved");
    assert_index(&storage, target, "新题面", mtime);
    storage.upsert_note_index(target, empty, 0).await.unwrap();
    assert_index(&storage, target, "新题面", mtime);
    storage
        .sync_card_deck_cards(target, &card_deck::parse(empty).unwrap())
        .unwrap();
    assert_reviewed(&storage, target, "moved");
    let reopened = Storage::open(config.path()).unwrap();
    reopened.open_vault(dir.path(), &[]).await.unwrap();
    assert_reviewed(&reopened, target, "moved");
}

#[tokio::test]
/// 旧空组与当前文件时间戳相同，打开和保存仍须按最新正文同步。损坏时保留历史。
async fn stale_word_group_cannot_erase_history_or_restore_old_index() {
    let (storage, _config, dir) = testutil::test_storage().await;
    let vault = VaultState::new();
    vault.set_root(dir.path().to_owned()).unwrap();
    let path = "组.qword";
    let empty = r#"{"words":[]}"#;
    let text = r#"{"words":[{"id":"word","word":"durable","meaning":"持久的"}]}"#;
    let mtime = vault.write_note(path, text).unwrap();
    storage
        .sync_word_group_cards(path, &word_group::parse(text).unwrap())
        .unwrap();
    review(&storage, "word").await;
    let stale = [(path.to_owned(), empty.to_owned(), mtime)];
    storage.open_vault(dir.path(), &stale).await.unwrap();
    assert_reviewed(&storage, path, "word");
    assert_index(&storage, path, "durable", mtime);
    let changed = text.replace("durable", "lasting");
    let updated = vault.write_note(path, &changed).unwrap();
    let old = word_group::parse(empty).unwrap();
    storage.sync_word_group_cards(path, &old).unwrap();
    assert_reviewed(&storage, path, "word");
    assert_eq!(storage.inner.cards.cards_of(path)[0].back, "lasting");
    assert_index(&storage, path, "lasting", updated);
    vault.write_note(path, "{").unwrap();
    storage.rescan_vault(dir.path(), &stale).await.unwrap();
    assert!(storage.sync_word_group_cards(path, &old).is_err());
    assert_reviewed(&storage, path, "word");
    vault.write_note(path, empty).unwrap();
    storage
        .sync_word_group_cards(path, &word_group::parse(text).unwrap())
        .unwrap();
    assert!(storage.inner.cards.cards_of(path).is_empty());
}
