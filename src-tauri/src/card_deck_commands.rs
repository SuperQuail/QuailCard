//! 独立卡组（.qdeck）相关命令：参数接收与用例委派。

use tauri::State;

use crate::{
    error::CommandError, models::NoteFile, services::card_deck, storage::Storage,
    vaultfs::VaultState,
};

/// 在指定文件夹新建独立卡组文件（1 张空问答草稿页），返回可打开的文件内容。
#[tauri::command]
pub async fn create_card_deck(
    vault: State<'_, VaultState>,
    storage: State<'_, Storage>,
    folder: String,
    title: String,
) -> Result<NoteFile, CommandError> {
    card_deck::create(vault.inner(), storage.inner(), &folder, &title).await
}
