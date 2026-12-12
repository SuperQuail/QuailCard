import { expect, test } from "vitest";
import { expandAgentScope } from "./agentScope";

const documents = ["英语/语法.md", "英语/词汇/四级.qword", "英语/语法.qdeck", "英语二/写作.md"].map(path => ({ path }));

test("目录和文件取并集，按路径边界隔离同名前缀，新增资料动态生效", () => {
  expect(expandAgentScope(["英语/", "英语/词汇/", "英语/语法.md"], documents)).toEqual(documents.slice(0, 3).map(d => d.path));
  expect(expandAgentScope(["英语/"], [...documents, { path: "英语/新课.md" }])).toContain("英语/新课.md");
});

test("只有用户主动清空引用才会给出全库范围，失效条目明确报错", () => {
  expect(expandAgentScope([], documents)).toEqual([]);
  expect(() => expandAgentScope(["已删除/"], documents)).toThrow("已失效");
  expect(() => expandAgentScope(["英语/", "不存在.md"], documents)).toThrow("不存在.md");
});
