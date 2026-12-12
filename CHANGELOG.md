# Changelog

<!-- qegg:release 0.8.0 -->
## v0.8.0 - 2026-12-12

### Features

- [`97d7c84`](https://github.com/SuperQuail/QuailCard/commit/97d7c849e3f0f2d7a802c0c985d67cc66bc4dde5): 升级本机 MCP 工具集：为 `read_note` 补充 `endLine`、`maxChars`、紧凑行格式与 4 MiB 范围读取能力，并新增 `list_notes`、`get_note_outline`、`search_in_note`、`patch_note`、`get_backlinks`、`read_word_group`、`append_word_group`、`read_card_deck`、`append_card_deck`、`get_card`、`get_memory` 共 11 个工具；同时修复 `start_card_generation` 提示词工具名错误、`finish_card_generation` 采纳失败丢会话、`undo_change` 撤销 `.qdeck` 失败与填空卡 `save_card` 强制要求 `back` 等问题。

### Bug Fixes

- [`d59adf1`](https://github.com/SuperQuail/QuailCard/commit/d59adf12fc31fe73aae94882cb855c82840bf38e): 修复删除当前笔记后回退页正文为空、全局错误未展示、外观主题重启失效、中文输入法回车与 Esc 快捷键冲突、多层浮层 Esc 穿透、反链跨笔记行定位失效以及文件树多选误开笔记等前端交互问题；在单词组与独立卡组左栏直接提供复习与打字入口，并精简设置、Agent、视频与侧栏中的冗余副标题与重复标题。

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.7.0...app-v0.8.0
<!-- qegg:release:end -->

<!-- qegg:release 0.7.0 -->
## v0.7.0 - 2026-11-29

### Features

- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 粘贴给 Agent 的大图不再直接拒绝：超过 5 MiB 的图片先按 2048 长边、逐步降质压缩成 WebP（或 JPEG），压到预算内再发送；压不下来才提示截取更小范围。截图里的文字优先保持清晰。
- [`9e1af4c`](https://github.com/SuperQuail/QuailCard/commit/9e1af4ce1dc138bb9642b6841506678e48faf478): Agent 现在可以创建与更新单词组（`.qword`）：提交结构化词表即可写入，页 id 由后端生成，保存后立即生成单词卡片；更新按单词沿用原页与复习历史，未出现在新词表里的页会连复习记录一起删除。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 选择并打开 Vault 文件夹时自动启动本机 MCP 服务（Streamable HTTP + Bearer Token 鉴权），向外部 Agent 客户端提供笔记、单词组、独立卡组、词典、5 步拆卡、单卡保存、视频转录与抽帧、只读复习看板、撤销与长期记忆能力；离开知识库或退出应用时自动停止，并在底部状态栏与设置页提供状态展示与一键复制配置。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 新增独立卡组（`.qdeck`）文件与分页编辑器，支持脱离 Markdown 笔记直接编写与维护问答、填空卡片，并同步接入文件树、复习入口、Agent 与本机 MCP 工具链。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 笔记编辑与阅读模式支持选中任意文本右键（或经划词浮条）调用 DeepSeek TTS 朗读：自动清洗锚点与专有标记、按句分段连续播放并预取下一段，配套暂停与停止控制胶囊，并与复习读题全局互斥不叠音。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 全面增强 Markdown 编辑与阅读体验：补齐正文右键菜单、快捷排版与 Tab 缩进、标准外链安全打开、任务复选框直接勾选、引用左竖线与标题留白、荧光高亮与可折叠 Callout 提示块、表格内公式与双链、行内标签高亮补全与联动筛选、双链标题定位补全、图片灯箱与文件框/GIF 导入、斜杠插入、网页富文本粘贴转 Markdown、脚注与章节折叠、公式实时预览、纯源码模式、护眼行宽与字体设置，并拉齐卡片与 Agent 的标题层级及代码块高亮。
- [`697baf4`](https://github.com/SuperQuail/QuailCard/commit/697baf4d509d53428a983be86ab22339881a4e78): 笔记正文支持多行块级公式：`$$` 独占一行开头、再用另一行 `$$` 结尾时，中间可以跨任意多行，编辑区、阅读模式和 Agent 回复里都按块级公式渲染。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 升级复习中心：新增填空卡（Cloze）、单词卡认词速刷模式、按目录/标签/题型自定义组卷与每日复习上限、近 12 周学习热力图看板、评分撤回与 AI 判分后人机协同改档，并支持卡片内 Markdown 富文本渲染。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): AI 问答复习新增语音模拟面试能力：支持 DeepSeek 在线 ASR 与本地 Whisper 离线口述作答、DeepSeek TTS 语音读题与面试官追问；同时内置置顶 DeepSeek 官方供应商，方便直接配置密钥。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): 笔记划词新增内置 ECDICT 查词浮窗与一键收入生词本单词组；支持从 TXT/CSV/TSV 词表离线批量导入生成 `.qword` 并自动补全音标释义；打字背诵新增乱序排列开关。
- [`1eeb965`](https://github.com/SuperQuail/QuailCard/commit/1eeb965843c512f11fbf071c9b349df54b3bc9c9): 单词组编辑界面重排：左栏单词列表常驻，搜索、筛选、翻页与「添加单词」都在这里；单词与音标并排占第一行，释义与例句并排铺满剩余高度。去掉复制本页、页码、卡片数与右侧栏重复的收起按钮，打字背诵与复习本组收敛到右侧卡片面板。
- [`cd9e7ec`](https://github.com/SuperQuail/QuailCard/commit/cd9e7ecf17d97c0a32d37e0922cf9c3ab6abd543): 单词发音改用有道词典的真人录音（美音），比合成语音更接近词典腔；接口不可用时自动退回 Edge TTS，再退回浏览器语音，音源与回退结果都进本地缓存。

### Bug Fixes

- [`ced0202`](https://github.com/SuperQuail/QuailCard/commit/ced0202265609ca9d5fa9d1fb56171de9265bbf5): Agent 写笔记与卡片时按应用支持的 LaTeX 写法输出公式：行内用 `$…$`，独占一行的块级公式用 `$$…$$`，避免生成渲染不出来的多行公式。
- [`950c402`](https://github.com/SuperQuail/QuailCard/commit/950c402e6086a226a6033166e4baf38509f4aa01): AI 复习判定、面试官追问和独立拆卡统一使用所选模型的最大输出 token 设置。

### Build

- [`6ca04ed`](https://github.com/SuperQuail/QuailCard/commit/6ca04ed61413434c0c72047374c8406041c890b5): Windows 安装包改为只提供 NSIS 安装器（`*-setup.exe`），不再生成 MSI；预发布版本号也不会再因为 WiX 的纯数字版本要求而打包失败。

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.6.0...app-v0.7.0
<!-- qegg:release:end -->

<!-- qegg:release 0.6.0 -->
## v0.6.0 - 2026-11-03

### Features

- [`a6ed3bf`](https://github.com/SuperQuail/QuailCard/commit/a6ed3bf02d3491ba7001108c6fe2f2245df3c666): 看中文释义逐字母打出英文单词，每个单词重复多遍后进入模糊释义与已完成记录的记忆遍；带连击、手动翻页与自动朗读，练习成绩只做本次统计，不写入复习调度。
- [`2cc4d66`](https://github.com/SuperQuail/QuailCard/commit/2cc4d6606c06586b812c74e4e43750e8076157e8): 打字背诵兼容单词组：单词组编辑区可直接开始练习，范围按「本组 / 全部单词」展示；开始前先落盘并重载卡片，单词组保存后卡片变化会重建词池，避免练到已改或已删的单词。 ([#2](https://github.com/SuperQuail/QuailCard/pull/2) by @Wsrsq)
- [`2cc4d66`](https://github.com/SuperQuail/QuailCard/commit/2cc4d6606c06586b812c74e4e43750e8076157e8): 新增单词组（`.qword`）文件：右键即可创建，按页编写单词并在保存时自动生成单词卡片，音标可根据单词自动查询。 ([#2](https://github.com/SuperQuail/QuailCard/pull/2) by @Wsrsq)

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.5.0...app-v0.6.0
<!-- qegg:release:end -->

<!-- qegg:release 0.5.0 -->
## v0.5.0 - 2026-10-31

### Features

- [`833baef`](https://github.com/SuperQuail/QuailCard/commit/833baef63be8faa9ad0027a369d3b5d83188c569): 右侧栏新增标签与大纲，frontmatter 只读展示。
- [`c261927`](https://github.com/SuperQuail/QuailCard/commit/c261927d94bf59a113443b20f5c35b09c4032608): 图片支持右键复制、另存为与定位到文件夹。
- [`6089536`](https://github.com/SuperQuail/QuailCard/commit/6089536d9057a9767900837041220b801201db2e): 支持 [[双链]] 与反链面板，改名时自动同步引用。
- [`d7b332b`](https://github.com/SuperQuail/QuailCard/commit/d7b332bb051d102bb26fccdfd365cca53b3a67d6): 删除走系统回收站，还原后卡片与复习记录自动接回。

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.4.0...app-v0.5.0
<!-- qegg:release:end -->
