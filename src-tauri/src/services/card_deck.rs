//! 独立卡组（.qdeck）用例：新建文件与保存编排。
//!
//! 顺序契约与单词组完全一致：parse/校验 → 写文件 → upsert 索引 → 同步卡片。
//! 校验失败绝不落盘；卡片同步失败时文件已保存，返回可重试的 CARD_DECK_SYNC_ERROR。

use crate::{
    card_deck,
    error::CommandError,
    models::NoteFile,
    storage::Storage,
    vaultfs::{documents::DocumentKind, VaultState},
};

/// 新建独立卡组：生成 1 张空问答草稿页并写入文件，返回可打开的文件内容。
pub(crate) async fn create(
    vault: &VaultState,
    storage: &Storage,
    folder: &str,
    title: &str,
) -> Result<NoteFile, CommandError> {
    let document = card_deck::initial_document();
    let content = card_deck::serialize(&document)?;
    let path = vault.create_card_deck_file(folder, title, &content)?;
    let (content, mtime) = vault.read_note(&path)?;
    storage.upsert_note_index(&path, &content, mtime).await?;
    if let Err(error) = storage.sync_card_deck_cards(&path, &document) {
        eprintln!("CARD_DECK_CREATE_SYNC_ERROR(detail): {error} path={path}");
    }
    Ok(NoteFile {
        title: crate::vaultfs::documents::title_from_path(&path),
        path,
        content,
        mtime,
    })
}

/// 保存独立卡组：先校验再落盘，随后同步索引与卡片，返回新修改时间。
pub(crate) async fn save(
    vault: &VaultState,
    storage: &Storage,
    path: &str,
    content: &str,
) -> Result<i64, CommandError> {
    if DocumentKind::of_path(path) != Some(DocumentKind::CardDeck) {
        return Err(CommandError::validation("不是独立卡组文件"));
    }
    let document = card_deck::parse(content)?;
    let mtime = vault.write_note(path, content)?;
    storage.upsert_note_index(path, content, mtime).await?;
    if let Err(error) = storage.sync_card_deck_cards(path, &document) {
        eprintln!("CARD_DECK_SYNC_ERROR(detail): {error} path={path}");
        return Err(CommandError::new(
            "CARD_DECK_SYNC_ERROR",
            "卡组已保存，但卡片同步失败，请重试",
        ));
    }
    Ok(mtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        card_deck::{CardDeckDocument, DeckCardPage, FORMAT_VERSION},
        storage::testutil,
    };

    fn vault_state(vault: &testutil::TempDir) -> VaultState {
        let state = VaultState::new();
        state.set_root(vault.path().to_path_buf()).unwrap();
        state
    }

    #[tokio::test]
    /// 新建卡组落盘 .qdeck，保存完整问答与挖空页后物化卡片并可被搜索命中。
    async fn create_and_save_deck_materializes_qa_and_cloze_cards() {
        let (storage, _config, vault) = testutil::test_storage().await;
        let state = vault_state(&vault);

        let file = create(&state, &storage, "面试", "Java并发").await.unwrap();
        assert_eq!(file.path, "面试/Java并发.qdeck");
        assert_eq!(file.title, "Java并发");
        assert!(storage
            .list_note_cards(&file.path)
            .await
            .unwrap()
            .is_empty());

        let content = card_deck::serialize(&CardDeckDocument {
            format_version: FORMAT_VERSION,
            cards: vec![
                DeckCardPage {
                    id: "c-qa".into(),
                    archived: false,
                    trashed: false,
                    kind: "qa".into(),
                    front: "synchronized 与 ReentrantLock 的区别？".into(),
                    back: "前者是 JVM 关键字自动释放，后者是 API 支持中断与公平锁。".into(),
                    detail: "Java 并发".into(),
                    rubric: vec!["JVM 关键字".into(), "可中断/公平锁".into()],
                },
                DeckCardPage {
                    id: "c-cloze".into(),
                    archived: false,
                    trashed: false,
                    kind: "cloze".into(),
                    front: "volatile 保证 {{c1::可见性}} 与 {{c2::禁止指令重排}}".into(),
                    back: "但不保证复合操作原子性".into(),
                    detail: String::new(),
                    rubric: vec![],
                },
            ],
        })
        .unwrap();

        save(&state, &storage, &file.path, &content).await.unwrap();
        let cards = storage.list_note_cards(&file.path).await.unwrap();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].kind, "qa");
        assert_eq!(cards[0].rubric_points, vec!["JVM 关键字", "可中断/公平锁"]);
        assert_eq!(cards[1].kind, "cloze");
        assert!(cards[1].front.contains("{{c1::可见性}}"));

        let hits = storage.search("指令重排").await.unwrap();
        assert!(hits.notes.iter().any(|hit| hit.path == file.path));
    }
}
