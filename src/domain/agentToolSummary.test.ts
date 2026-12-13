import { expect, test } from "vitest";
import type { AgentToolRow } from "./agent";
import { toolAction, toolSummary } from "./agentToolSummary";

/** 默认使用截图中的公开结果，不依赖工具检查面板或请求内容。 */
function cards(overrides: Record<string, string | undefined> = {}): AgentToolRow {
  const fields = { "结果偏移": "12", "下一偏移": "13", "总数": "33", "结果上限": "1", "结果已截断": "是", ...overrides };
  return {
    id: "call", name: "list_cards", state: "ok", summary: "工具执行完成",
    details: Object.entries(fields).flatMap(([label, value]) => value === undefined ? [] : [{ label, value }]),
  };
}

test("合并使用中文动作，未知名称原样返回", () => {
  expect(toolAction("list_cards")).toBe("读取卡片");
  expect(toolAction("read_note")).toBe("读取笔记");
  expect(toolAction("search_cards")).toBe("搜索卡片");
  expect(toolAction("other_tool")).toBe("other_tool");
  expect(toolAction("constructor")).toBe("constructor");
});

test("按结果偏移给出从 1 开始的单张序号和连续范围", () => {
  expect(toolSummary(cards({ "输入·偏移": "12", "输入·上限": "1" })))
    .toEqual({ title: "已读取第 13 张卡片", meta: "共 33 张" });
  expect(toolSummary(cards({ "结果上限": "3", "下一偏移": "15" })))
    .toEqual({ title: "已读取第 13–15 张卡片", meta: "共 33 张" });
});

test("末页以总数为终点，区分空集合与请求越界后返回的空页", () => {
  const last = { "下一偏移": undefined, "结果已截断": "否", "结果上限": "5" };
  expect(toolSummary(cards({ ...last, "结果偏移": "30" })))
    .toEqual({ title: "已读取第 31–33 张卡片", meta: "共 33 张" });
  expect(toolSummary(cards({ ...last, "结果偏移": "32" })))
    .toEqual({ title: "已读取第 33 张卡片", meta: "共 33 张" });
  expect(toolSummary(cards({ ...last, "结果偏移": "0", "总数": "0" })))
    .toEqual({ title: "暂无卡片", meta: "共 0 张" });
  expect(toolSummary(cards({ ...last, "输入·偏移": "99", "结果偏移": "33" })))
    .toEqual({ title: "本页无卡片", meta: "共 33 张" });
});

test("缺失、矛盾或不安全的结果只展示动作，输入不能补足证据", () => {
  const fallback = { title: "读取卡片" };
  for (const field of ["结果偏移", "下一偏移", "总数", "结果上限", "结果已截断"]) {
    expect(toolSummary(cards({ "输入·偏移": "12", "输入·上限": "1", [field]: undefined }))).toEqual(fallback);
  }
  for (const total of ["", "-1", "33.5", "3e2", " 33", "9007199254740992", "12"]) {
    expect(toolSummary(cards({ "总数": total }))).toEqual(fallback);
  }
  for (const fields of [{ "结果偏移": "34" }, { "结果上限": "0" }, { "下一偏移": "14" },
    { "结果已截断": "否" }, { "结果数量": "2" }, { "总数": "13", "结果已截断": "否" }]) {
    expect(toolSummary(cards(fields))).toEqual(fallback);
  }
  const duplicate = cards();
  duplicate.details?.push({ label: "总数", value: "34" });
  expect(toolSummary(duplicate)).toEqual(fallback);
});

test("具体文案保留原样，只有成功的 list_cards 可使用卡片序号", () => {
  const row = cards();
  for (const [state, summary] of [["ok", "安全摘要"], ["running", "正在读取"],
    ["error", "工具执行已停止"], ["ok", "工具执行完成，返回 1 项（预览）"]] as const) {
    expect(toolSummary({ ...row, state, summary })).toEqual({ title: summary });
  }
  expect(toolSummary({ ...row, state: "running", summary: "工具尚未完成" })).toEqual({ title: "读取卡片" });
  expect(toolSummary({ ...row, errorCode: "AGENT_CANCELLED" })).toEqual({ title: row.summary });
  expect(toolSummary({ ...row, name: "search_cards" })).toEqual({ title: "搜索卡片" });
});

test("成功收据和通用返回数量不代表写入已生效", () => {
  const row = { ...cards(), name: "edit_note", details: [] };
  expect(toolSummary(row)).toEqual({ title: "编辑笔记" });
  expect(toolSummary({ ...row, summary: "工具执行完成，返回 4 项" }))
    .toEqual({ title: "编辑笔记", meta: "返回 4 项" });
});
