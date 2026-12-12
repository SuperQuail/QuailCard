import { BookMarked, FileText, Folder, Layers } from "@lucide/vue";
import type { Component } from "vue";
import type { MentionKind } from "./agentMentionCandidates";

/**
 * 引用类型的图标映射：候选浮层与已选标签共用，避免两处各写一份类型判断。
 * 图标只表达类型差异，颜色沿用主题的次要文字色。
 */
export const MENTION_ICONS: Record<MentionKind, Component> = {
  note: FileText,
  wordGroup: BookMarked,
  cardDeck: Layers,
  folder: Folder,
};

/** 引用类型的中文说明，用于悬停提示与无障碍名称。 */
export const MENTION_KIND_LABELS: Record<MentionKind, string> = {
  note: "Markdown 笔记",
  wordGroup: "单词组",
  cardDeck: "独立卡组",
  folder: "文件夹",
};
