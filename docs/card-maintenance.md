# 在原题库上整理卡片

## 先预览，再决定是否修改

在 QuailCard 的助手对话里选中资料后，可以这样说。

> 检查这篇笔记的重复题，试着从四十七张精简到三十六张。先给我看合并建议，保留复习记录，不要另建卡组。

这里的题量仅作示例。确认哪些题目考查同一个知识点后，再让助手应用这一批。合并会沿用保留题的身份、排期和历史，把其余题目归档。每张来源题仍保存自己的作答记录，保留题的成绩不会叠加其他题的分数。拆分时第一题沿用原卡身份，其余题从新卡开始。

| 需要做的事 | 可以直接说 |
| --- | --- |
| 单题改写 | 把这道题改成面试问法，精简答案，保留采分点。 |
| 查重 | 找出 JVM、Java 虚拟机和 Java Virtual Machine 相关的卡，结合答案解释哪些可能重复。 |
| 追溯来源 | 列出这篇笔记各节关联的卡片数，分别标出没有关联和原文已变化的部分。 |
| 定向复习 | 从这些笔记里选最近容易忘的 10 张，先练难的。这次仅练习。 |
| 回顾学习 | 分析近七天正式复习中经常遗漏的采分点，只在需要时查看具体回答。 |
| 修正操作 | 撤销刚才那批卡片修改。 |

## 从已有题单生成草稿

笔记里的「AI 拆卡」、学习助手和 MCP 都会在当前材料范围内识别问答、带题号的习题和选择题。问答卡默认沿用能识别的完整题面，混合模式优先用问答卡承接原题。例如原文问「读多写少时如何选用锁？换成写多读少时，结论会变吗？」，这两个追问会留在同一张卡上。原有选项按行显示，答案和解析用于组织背面与采分点。普通说明文字仍可提炼成新的问题。

调用 `generate_cards` 或 `start_card_generation` 时，省略 `options.preserveOriginalQuestions` 会自动识别。设为 `true` 也会尝试保留零散问句，设为 `false` 可以按要求改写或拆小题。每个 `itemId` 的 `sourceRange` 应含完整题干、选项及对应解答。遇到 `INCOMPLETE_QUESTION` 或 `AMBIGUOUS_QUESTION`，用原 `itemId` 重新提交单题范围。文档本身只给出部分题面时，需要先选中完整材料。

## 在对话里确认卡片操作

草稿生成后，在消息里逐张勾选，输入框上方显示目标笔记和选中数。「查看草稿」可跳回当前批次。「采纳」只保存选中的新卡。「暂不采纳」会结束该批次的等待，保留历史草稿。之后在原消息点「选择采纳」可以重新选择。已采纳的卡片和仅供对照的旧卡不会再次加入。

移入回收站和永久删除前，输入框上方会显示目标文档、受影响的张数和最多五个题目预览。混合批次同时显示改动总数，确认会提交整批。点击「取消」或在确认栏里按 Esc 可拒绝本次操作。等待删除确认时关闭对话或停止任务也不会提交。预览后文档版本有变化时，需要重新读取并确认。外部 MCP 客户端仍通过桌面弹窗确认，普通卡片侧栏沿用原有交互。

## 暂停、归档和删除

Markdown 笔记的卡片侧栏可以切换「当前」「归档」「回收站」。暂停的卡片留在当前列表，可随时恢复。独立卡组和单词组在各自编辑器里维护正文，也可以让助手按页面 ID 修改。

| 操作 | 结果 |
| --- | --- |
| 暂停 | 保留内容、排期和历史，停止出题。 |
| 归档 | 从普通列表和复习队列隐藏，历史仍可查询。 |
| 解除关联 | 清除原文定位，保留卡片和成绩。 |
| 移至回收站 | 隐藏卡片，保留内容与历史以供恢复。复习查询暂时排除它。 |
| 永久删除 | 只接受已回收项，需要确认。移除卡片及其正式复习记录，无法撤销。 |

卡片批次可以跨重启撤销。涉及的文档、卡片或复习成绩发生变化后，撤销会被拒绝，以免覆盖新的内容或作答。此时可以重新读取卡片再做定向修改。

## 助手和 MCP 调用约定

- `list_cards` 默认给摘要。审核完整题目用 `detailLevel: "full"`，按 `nextOffset` 翻页。`get_cards` 默认给完整题目，可以用 `cardIds` 只取需要核对的卡。三个查询工具 `list_cards`、`get_cards`、`search_cards` 共用下文的精简选项。
- `search_cards` 默认查完整题干、答案、解析和采分点。`mode: "semantic"` 时，调用方可传 `relatedTerms` 提供别名和改写问法。本地按字词相似度排序并给出命中依据，不使用向量模型。查重时需要再核对题目、答案和原文，不能仅凭分数合并。
- `batch_edit_cards` 使用单篇查询顶层的 `revision` 作为 `expectedRevision`。预览传 `dryRun: true`，确认后沿用同一版本和操作列表提交。若版本冲突，重新读取并评估差异。预览中新卡的 ID 不作为正式身份使用。
- `update_card` 只提交需要修改的字段。改题可用单卡版本，修改原文行号必须用整篇版本。`create_cards` 精确追加问答或填空卡。移动到其他文档时同时校验资料范围，可带 `targetRevision`。跨文档来源需同时获得原笔记的读取权限。
- `set_card_status` 使用 `active`、`suspended` 或 `archived`。`delete_card` 支持 `trash`、`restore`、`archive`、`unlink` 和 `permanent`。删除要取得用户明确授权并传 `confirmDelete: true`。`undo_card_edit` 用原路径和 `undoId` 撤销整个批次。
- `update_card_deck` 和 `update_word_group` 使用 `expectedHash` 与已有页的 `cardId`。未提交的页面默认保留，指定 `missingCardPolicy` 可归档或经确认移入回收站。文档改动使用 `undo_change`。旧日志缺少状态快照时不会猜测原状态。

## 批量查题与按需核对原文

先按笔记分页取题面、答案、采分点、解析和来源位置。用 `nextOffset` 继续翻页，保留顶层 `revision`。只审核内容时可从 `include` 中去掉 `source`。

```typescript
list_cards({
  path: "Java基础.md",
  detailLevel: "full",
  compact: true,
  include: ["content", "rubric", "detail", "source"]
})
```

`compact: true` 保留每张卡的 `cardId`、`path`、`revision`、`kind`、`status` 和 `position`。采分点只用 `rubric`，调度只用 `schedule`，不再附带 `id`、`notePath`、`rubricPoints`、`sourceRef` 和顶层调度副本。`compact` 不改变摘要长度、搜索排序和分页。需要统计时可选 `statistics`，或用 `includeStats` 单独控制。

| 读取需求 | 调用方式 |
| --- | --- |
| 只看章节、起止行、关系和失效状态 | `include: ["source"]` |
| 只取已关联的原文摘录 | `include: ["sourceExcerpt"]`，从 `source.excerpt` 读取 |
| 同时看位置和原文 | `include: ["source", "sourceExcerpt"]` |
| 隐藏全部来源字段 | `includeSource: false`，优先于 `include` |

未传 `include` 时，`compact: true` 的完整查询只返回来源位置。旧客户端不传 `compact` 和 `include` 的完整查询仍返回兼容字段和完整来源。**显式使用 `include` 的调用方**如果以前靠 `source` 读取原文，现在需要额外选择 `sourceExcerpt`。`get_card_sources` 继续用 `includeExcerpt` 控制摘录。

同一段原文可能关联多张卡。核对时可以只取其中一张，节省传输量。若 `linkStatus` 为 `stale`，返回的是历史摘录，先与当前原文核对。`restricted` 表示没有原笔记的权限，`unlinked` 表示没有可用的来源选区，两种情况都不返回摘录。

```typescript
get_cards({ path: "Java基础.md", cardIds: [cardId], compact: true, include: ["source", "sourceExcerpt"] })
```

## 补标来源关系

生成卡片时，在 `emit_card` 顶层传 `relation`。原题或直接摘录用 `direct`，依照原文改写、归纳用 `derived`，有依据的拓展用 `extended`，无法判断用 `unknown`。保留原题模式下，后端实际还原原题时记录 `direct`。关闭原文关联或无法定位时不创建选区。历史卡缺少关系时，查询显示 `unknown`，不会自动回填。

审核后，`update_card` 或 `batch_edit_cards` 的 `update` 可以只提交 `source.relation`，也可以同时修改题答。使用单篇查询的顶层 `revision`，先预览。

```typescript
batch_edit_cards({
  path: "Java基础.md",
  expectedRevision: page.revision,
  dryRun: true,
  operations: [
    { action: "update", cardId, source: { relation: "derived" } }
  ]
})
```

仅补标会原样保留行内选区、原文快照、调度和复习历史。来源必须是本篇笔记内仍有效的选区。来源缺失、失效、跨文档或版本冲突时，整批放弃写入。要重新关联原文时，明确提交 `startLine` 和 `endLine`。预览无误后用相同版本和操作列表提交，保留返回的 `undoId` 以便整批撤销。

## 原文、生成与学习数据

`get_card_sources` 按 Markdown 笔记检查来源。行号从 1 开始，包含起止行。优先定位已有且唯一的 `^块标记`，有歧义或原文变化时保留旧快照并标记过期。没有稳定块标记时使用选区和上下文。笔记身份目前采用相对路径。章节关联数只表示存在有效来源，不能据此推断知识点已经全部覆盖。

`generate_cards` 和 MCP 的 `start_card_generation` 支持追加、查漏补缺、重新生成，支持多章节和行范围。可选问答、填空、单词或混合题型，目标数量为 1 至 50 张。重新生成先展示与旧卡的差异，采纳只会新增卡片。要修改原题可通过原地编辑保留历史。

`start_review` 可按今日到期、笔记、指定卡片、薄弱项、错题、新卡或随机组卷。`practiceOnly: true` 不提交正式评分，不修改排期。MCP 的 `get_review_queue` 用于查询队列。

`get_review_stats` 可按卡片、笔记、文件夹或日期汇总。`days` 包含当天，`tzOffsetMinutes` 使用相对 UTC 的分钟偏移，未传为 0。耗时单位为毫秒。实测保持率按 Hard 和 Good 在已知评分中的占比计算，预测回忆率由当前调度状态估算。

`get_review_history` 默认隐藏作答和可能包含答案的题面。用户明确需要分析时才传 `includeAnswers: true`。旧记录中缺少的回答、题面和耗时保持为空，不用今天的题面补写历史。
