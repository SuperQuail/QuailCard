import type { NoteSummary } from "../../domain/types";
import { documentKindOf } from "../../domain/documentKind";

/**
 * `@` 引用候选的纯函数层：候选构建、光标处触发判定、模糊匹配与文本回写。
 *
 * 放在组件之外的原因：这些规则要能被单元测试直接锁定，且不依赖 DOM、光标与输入法状态。
 * 约定：写入 `selectedPaths` 的条目要么是文件路径，要么是以 `/` 结尾的文件夹路径。
 */

/** 引用类型：与文档类型一一对应，文件夹由路径推导。 */
export type MentionKind = "note" | "wordGroup" | "cardDeck" | "folder";

/** 单个候选：显示名、父目录、类型与排序信息。 */
export interface MentionCandidate {
  /** 写入 selectedPaths 的条目；文件夹以 `/` 结尾。 */
  path: string;
  kind: MentionKind;
  /** 显示名：文件全名或文件夹最后一段。 */
  label: string;
  /** 父目录（以 `/` 结尾），顶层为空串，用于区分同名文件。 */
  parent: string;
  /** 命中得分，越大越靠前；仅用于排序，不对外暴露语义。 */
  score: number;
  /** 是否属于「最近使用」分组。 */
  recent: boolean;
  /** 是否已在当前引用范围内。 */
  selected: boolean;
}

/** 光标处正在进行的 `@` 触发：`start` 是 `@` 的下标，`query` 是其后的关键词。 */
export interface MentionRange {
  start: number;
  query: string;
}

/** 关键词为空时先给最近使用，再给其余资料。 */
const RECENT_LIMIT = 8;
/** 候选上限：浮层不挤版，超过部分靠滚动。 */
const CANDIDATE_LIMIT = 12;
/** `@` 之前出现这些字符视为邮箱或账号，不触发引用。 */
const EMAIL_PREFIX = /[A-Za-z0-9._+-]/;
/** 关键词里出现空白、另一个 `@` 或标点即视为普通正文，引用随之结束。 */
const QUERY_TERMINATOR = /[\s@，。、；：！？,;:!?（）()【】\[\]<>"'《》]/;

/** 路径对应的引用类型；文件夹只看末尾斜杠，文件复用统一的文档类型判定。 */
export function mentionKindOf(path: string): MentionKind {
  if (path.endsWith("/")) return "folder";
  const kind = documentKindOf(path);
  return kind === "wordGroup" ? "wordGroup" : kind === "cardDeck" ? "cardDeck" : "note";
}

/** 父目录（以 `/` 结尾）；顶层文件返回空串。文件夹条目先去掉末尾斜杠再取父级。 */
export function parentPathOf(path: string): string {
  const trimmed = path.endsWith("/") ? path.slice(0, -1) : path;
  const cut = trimmed.lastIndexOf("/");
  return cut < 0 ? "" : trimmed.slice(0, cut + 1);
}

/** 显示名：文件全名；文件夹去掉末尾斜杠后取最后一段。 */
export function mentionLabelOf(path: string): string {
  const trimmed = path.endsWith("/") ? path.slice(0, -1) : path;
  const cut = trimmed.lastIndexOf("/");
  return cut < 0 ? trimmed : trimmed.slice(cut + 1);
}

/** 由笔记路径推导全部祖先文件夹（含中间层），去重后按路径排序。 */
export function folderPathsOf(notes: NoteSummary[]): string[] {
  const folders = new Set<string>();
  for (const note of notes) {
    const parts = note.path.split("/");
    parts.pop();
    let prefix = "";
    for (const part of parts) {
      if (!part) continue;
      prefix += `${part}/`;
      folders.add(prefix);
    }
  }
  return [...folders].sort();
}

/** 候选全集：笔记本身加上由路径推导的文件夹，同一路径只出现一次。 */
export function buildMentionCandidates(notes: NoteSummary[]): MentionCandidate[] {
  const paths = new Set<string>();
  for (const note of notes) if (note.path) paths.add(note.path);
  for (const folder of folderPathsOf(notes)) paths.add(folder);
  return [...paths].sort().map(path => ({
    path,
    kind: mentionKindOf(path),
    label: mentionLabelOf(path),
    parent: parentPathOf(path),
    score: 0,
    recent: false,
    selected: false,
  }));
}

/**
 * 判定光标处是否存在有效触发。
 *
 * 规则：向前找到最近的 `@`，其前一个字符不能是邮箱/账号字符；`@` 与光标之间出现空白、标点或另一个
 * `@` 即视为普通正文（避免邮箱与长句中的 @ 误触发）。返回 `start` 与已输入的关键词。
 */
export function detectMention(text: string, caret: number): MentionRange | null {
  if (caret <= 0 || caret > text.length) return null;
  const before = text.slice(0, caret);
  const start = before.lastIndexOf("@");
  if (start < 0) return null;
  const previous = start > 0 ? before[start - 1] : "";
  if (previous && EMAIL_PREFIX.test(previous)) return null;
  const query = before.slice(start + 1);
  if (QUERY_TERMINATOR.test(query)) return null;
  return { start, query };
}

/**
 * 模糊匹配得分：文件名开头 > 文件名包含 > 路径包含 > 路径子序列；不匹配返回 -1。
 * 关键词为空时统一给 0，由排序规则决定先后。
 */
export function mentionScore(candidate: MentionCandidate, query: string): number {
  const needle = query.trim().toLowerCase();
  if (!needle) return 0;
  const label = candidate.label.toLowerCase();
  const path = candidate.path.toLowerCase();
  if (label.startsWith(needle)) return 4;
  if (label.includes(needle)) return 3;
  if (path.includes(needle)) return 2;
  let index = 0;
  for (const char of path) {
    if (char === needle[index]) index += 1;
    if (index === needle.length) return 1;
  }
  return -1;
}

/**
 * 生成浮层候选：过滤不匹配项，排序并标注「最近使用」与「已引用」。
 *
 * 关键词为空时最近使用排在最前；有关键词时按得分优先，同分再看最近使用与路径长度。
 */
export function matchMentionCandidates(
  candidates: MentionCandidate[],
  query: string,
  recentPaths: string[] = [],
  selectedPaths: string[] = [],
  limit = CANDIDATE_LIMIT,
): MentionCandidate[] {
  const recent = new Set(recentPaths);
  const selected = new Set(selectedPaths);
  const empty = !query.trim();
  const matched = candidates
    .map(candidate => ({ candidate, score: mentionScore(candidate, query) }))
    .filter(item => item.score >= 0)
    .sort((a, b) => {
      if (empty) {
        const recentDiff = Number(recent.has(b.candidate.path)) - Number(recent.has(a.candidate.path));
        if (recentDiff) return recentDiff;
      } else if (b.score !== a.score) return b.score - a.score;
      const recentDiff = Number(recent.has(b.candidate.path)) - Number(recent.has(a.candidate.path));
      if (recentDiff) return recentDiff;
      if (a.candidate.path.length !== b.candidate.path.length) return a.candidate.path.length - b.candidate.path.length;
      return a.candidate.path.localeCompare(b.candidate.path);
    })
    .slice(0, limit);
  return matched.map(({ candidate, score }) => ({
    ...candidate,
    score,
    recent: recent.has(candidate.path),
    selected: selected.has(candidate.path),
  }));
}

/**
 * 选中候选后回写正文：只移除当前 `@关键词`，保留光标前后原文，并返回新的光标位置。
 * 正文与记录的范围不一致（候选过期）时返回 null，调用方据此放弃本次选择。
 */
export function applyMention(text: string, range: MentionRange): { text: string; caret: number } | null {
  const end = range.start + 1 + range.query.length;
  if (text.slice(range.start, end) !== `@${range.query}`) return null;
  return { text: `${text.slice(0, range.start)}${text.slice(end)}`, caret: range.start };
}

/** 追加引用并去重；已存在时返回 null，表示无需再发事件。 */
export function nextSelectedPaths(current: string[], path: string): string[] | null {
  return current.includes(path) ? null : [...current, path];
}

/** 移除单个引用；不存在时返回 null。 */
export function removedSelectedPaths(current: string[], path: string): string[] | null {
  return current.includes(path) ? current.filter(item => item !== path) : null;
}

/** 最近使用：新的排最前，去重并截断。 */
export function pushRecentPath(recent: string[], path: string, limit = RECENT_LIMIT): string[] {
  return [path, ...recent.filter(item => item !== path)].slice(0, limit);
}
