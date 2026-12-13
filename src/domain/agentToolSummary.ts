import type { AgentToolRow } from "./agent";

const actions = new Map<string, string>([
  ["list_cards", "读取卡片"], ["get_cards", "读取卡片"], ["search_cards", "搜索卡片"],
  ["get_card_sources", "读取卡片来源"], ["generate_cards", "生成卡片"],
  ["create_cards", "创建卡片"], ["update_card", "更新卡片"], ["delete_card", "删除卡片"],
  ["batch_edit_cards", "批量编辑卡片"], ["set_card_status", "设置卡片状态"],
  ["undo_card_edit", "撤销卡片编辑"], ["start_review", "开始复习"],
  ["read_note", "读取笔记"], ["search_notes", "搜索笔记"],
  ["create_note", "创建笔记"], ["edit_note", "编辑笔记"],
  ["create_word_group", "创建单词组"], ["update_word_group", "更新单词组"],
  ["create_card_deck", "创建卡组"], ["update_card_deck", "更新卡组"],
  ["lookup_dictionary", "查询词典"], ["remember", "建议保存记忆"],
  ["video_transcript", "读取视频字幕"], ["video_transcript_read", "读取字幕分页"],
  ["video_shot", "读取视频画面"], ["video_note", "生成视频笔记"],
  ["get_review_stats", "查看复习统计"], ["get_review_history", "查看复习记录"],
  ["record_learning_progress", "记录学习进度"], ["get_learning_progress", "查看学习进度"],
  ["get_goal", "查看目标"], ["create_goal", "创建目标"], ["update_goal", "更新目标"],
  ["get_plan", "查看计划"], ["update_plan", "更新计划"],
  ["subagent", "创建子任务"], ["subagent_fork", "派生子任务"],
  ["send_message", "发送消息"], ["list_agents", "查看子任务"], ["interrupt_agent", "中断子任务"],
  ["unknown_tool", "未知工具"],
]);

/** 合并调用时只描述工具用途，成功收据也可能来自预览或待确认操作。 */
export function toolAction(name: string): string {
  return actions.get(name) ?? name;
}

/** 只接受后端公开计数的十进制表示，避免空串、指数和精度丢失。 */
function counter(value: string | undefined): number | undefined {
  if (typeof value !== "string" || !/^(0|[1-9]\d*)$/.test(value)) return undefined;
  const n = Number(value);
  return Number.isSafeInteger(n) ? n : undefined;
}

/** list_cards 的结果偏移已被钳制到总数，末页没有下一偏移；输入参数不能证明实际读取范围。 */
function cardPage(details: AgentToolRow["details"], count?: number) {
  if (!Array.isArray(details)) return;
  const fields = new Map<string, string>();
  for (const detail of details) {
    if (!detail || fields.has(detail.label)) return;
    fields.set(detail.label, detail.value);
  }
  const offset = counter(fields.get("结果偏移"));
  const total = counter(fields.get("总数"));
  const limit = counter(fields.get("结果上限"));
  if (offset === undefined || total === undefined || offset > total || !limit || limit > 200) return;

  const size = Math.min(limit, total - offset);
  const end = offset + size;
  if (fields.get("结果已截断") !== (end < total ? "是" : "否")) return;
  if (end < total ? counter(fields.get("下一偏移")) !== end : fields.has("下一偏移")) return;
  if (count !== undefined && count !== size) return;
  if (fields.has("结果数量") && counter(fields.get("结果数量")) !== size) return;

  const meta = `共 ${total} 张`;
  if (!size) return { title: total ? "本页无卡片" : "暂无卡片", meta };
  const range = size === 1 ? `${end}` : `${offset + 1}–${end}`;
  return { title: `已读取第 ${range} 张卡片`, meta };
}

/** 只改写公开历史中的固定占位文案，具体摘要（包括错误与运行进度）由后端负责。 */
export function toolSummary(row: AgentToolRow): { title: string; meta?: string } {
  const { name, summary, state, errorCode } = row;
  const original = { title: summary };
  if (state === "running" && summary === "工具尚未完成") return { title: toolAction(name) };
  if (state !== "ok" || errorCode) return original;

  const count = counter(/^工具执行完成，返回 (\d+) 项$/.exec(summary)?.[1]);
  if (summary !== "工具执行完成" && count === undefined) return original;
  if (name === "list_cards") {
    const page = cardPage(row.details, count);
    if (page) return page;
  }
  const title = toolAction(name);
  return count === undefined ? { title } : { title, meta: `返回 ${count} 项` };
}
