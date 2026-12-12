import type { NoteSummary } from "./types";

/** 在每次请求前用最新索引展开目录，空目录或失效引用绝不能变成代表全库的空数组。 */
export function expandAgentScope(selected: readonly string[], documents: readonly Pick<NoteSummary, "path">[]): string[] {
  if (!selected.length) return [];
  const paths = documents.map(document => document.path);
  const files = new Set(paths);
  const result = new Set<string>();
  for (const ref of selected) {
    const matches = ref.endsWith("/") ? paths.filter(path => path.startsWith(ref)) : files.has(ref) ? [ref] : [];
    if (!matches.length) throw new Error(`引用「${ref}」已失效或没有可用资料，请移除或重新选择。`);
    for (const path of matches) result.add(path);
  }
  return [...result];
}
