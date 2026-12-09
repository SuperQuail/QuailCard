---
type: feat
scope: mcp
packages:
  quailcard: minor
---

升级本机 MCP 工具集：为 `read_note` 补充 `endLine`、`maxChars`、紧凑行格式与 4 MiB 范围读取能力，并新增 `list_notes`、`get_note_outline`、`search_in_note`、`patch_note`、`get_backlinks`、`read_word_group`、`append_word_group`、`read_card_deck`、`append_card_deck`、`get_card`、`get_memory` 共 11 个工具；同时修复 `start_card_generation` 提示词工具名错误、`finish_card_generation` 采纳失败丢会话、`undo_change` 撤销 `.qdeck` 失败与填空卡 `save_card` 强制要求 `back` 等问题。
