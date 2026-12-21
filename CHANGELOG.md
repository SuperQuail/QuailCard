# Changelog

<!-- qegg:release 0.10.3 -->
## v0.10.3 - 2026-12-21

### Features

- [`6699d3b`](https://github.com/SuperQuail/QuailCard/commit/6699d3bc0fe9bf8d80793cf72851225374187c1e): Android 主界面没有打开笔记时显示「今日」一页纸：到期大数字、开始复习、统计与目标线、近 12 周热力图与最近编辑。 ([#12](https://github.com/SuperQuail/QuailCard/pull/12) by @Wsrsq)
- [`6699d3b`](https://github.com/SuperQuail/QuailCard/commit/6699d3bc0fe9bf8d80793cf72851225374187c1e): 复习看板改成一页纸：今日到期大数字、唯一主按钮、统计与目标线、近 7 天和近 12 周小图，自定义组卷折叠在页尾。
复习会话用真实剩余计算「还剩 N 张」和最多三层的卡片叠，评分后旧卡按方向滑走并尊重减少动效偏好。 ([#12](https://github.com/SuperQuail/QuailCard/pull/12) by @Wsrsq)

### Bug Fixes

- [`6699d3b`](https://github.com/SuperQuail/QuailCard/commit/6699d3bc0fe9bf8d80793cf72851225374187c1e): 修复 Android 启动页从 ZIP 导入 Vault 时确认框不出现、按钮一直转圈的问题。 ([#12](https://github.com/SuperQuail/QuailCard/pull/12) by @Wsrsq)

### Style

- [`6699d3b`](https://github.com/SuperQuail/QuailCard/commit/6699d3bc0fe9bf8d80793cf72851225374187c1e): 把浅色主题从暖纸改成冷白，深色改为冷黑，强调色换成松绿，与新版 UI 原型保持一致。 ([#12](https://github.com/SuperQuail/QuailCard/pull/12) by @Wsrsq)

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.10.2...app-v0.10.3
<!-- qegg:release:end -->

<!-- qegg:release 0.10.2 -->
## v0.10.2 - 2026-12-20

### Features

- [`11c62ee`](https://github.com/SuperQuail/QuailCard/commit/11c62ee68dbe15b45f4e358aa5b6ddbdcd2a3a51): 命令面板新增「导出当前笔记库为 ZIP」，复用 Vault ZIP 导出流程，可直接选择保存位置并导出全库（含卡片与复习历史）。 ([#10](https://github.com/SuperQuail/QuailCard/pull/10) by @Wsrsq)

### Bug Fixes

- [`11c62ee`](https://github.com/SuperQuail/QuailCard/commit/11c62ee68dbe15b45f4e358aa5b6ddbdcd2a3a51): 手机端设置改为先选分类再进详情：分类列表独占整屏，详情页可返回；设置行在窄屏改为上下排列，控件不再被截断。 ([#10](https://github.com/SuperQuail/QuailCard/pull/10) by @Wsrsq)
- [`11c62ee`](https://github.com/SuperQuail/QuailCard/commit/11c62ee68dbe15b45f4e358aa5b6ddbdcd2a3a51): Agent 页保留工具入口；点开视频转笔记的具体配置时改为独立子页，不再把配置叠在 MCP 设置下方，返回后回到 Agent。 ([#10](https://github.com/SuperQuail/QuailCard/pull/10) by @Wsrsq)

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.10.1...app-v0.10.2
<!-- qegg:release:end -->

<!-- qegg:release 0.10.1 -->
## v0.10.1 - 2026-12-20

### Bug Fixes

- [`a1f8b9c`](https://github.com/SuperQuail/QuailCard/commit/a1f8b9c61e09e5859e1f5e75497d150d4714ea92): 修复 macOS 发布构建中跨平台可用空间计算导致的编译失败。
<!-- qegg:release:end -->

<!-- qegg:release 0.10.0 -->
## v0.10.0 - 2026-12-20

### Features

- [`13d222d`](https://github.com/SuperQuail/QuailCard/commit/13d222d6a0b652a2c1e43e65d03c67f3dddce94d): Android 版可安装并离线使用笔记、卡片复习与内置词典：词典首次启动自动准备，视频转写使用系统 MediaCodec 解码音频；截图、本地 Whisper、OpenAI 登录与图片剪贴板因平台限制暂不可用，桌面功能保持不变。
- [`13d222d`](https://github.com/SuperQuail/QuailCard/commit/13d222d6a0b652a2c1e43e65d03c67f3dddce94d): Android 壳层适配：系统栏安全区与软键盘让位、返回键逐层关闭浮层/工作区、切后台落盘并在回前台重扫；触屏补齐文件树菜单与移动到目录、划词浮条与打字背诵的软键盘输入，桌面布局与交互保持不变。
- [`13d222d`](https://github.com/SuperQuail/QuailCard/commit/13d222d6a0b652a2c1e43e65d03c67f3dddce94d): Android 版固定使用应用专属目录作为 Vault，并新增 Vault ZIP 导入/导出：压缩包包含笔记、附件及 .quailcard 卡片与复习历史，不包含 API Key 与全局设置。图片附件与词表导入也支持系统文件选择器返回的 content URI。

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.9.0...app-v0.10.0
<!-- qegg:release:end -->

<!-- qegg:release 0.9.0 -->
## v0.9.0 - 2026-12-19

### Features

- [`f6bb534`](https://github.com/SuperQuail/QuailCard/commit/f6bb534fd916fe6877047a4836d1256cdbb27212): 学习助手在输入框上方统一显示草稿采纳、移入回收站和永久删除的确认栏。可以逐张勾选，暂不采纳后随时回到原消息重新选择，删除前可查看实际影响的数量和题目。
- [`f6bb534`](https://github.com/SuperQuail/QuailCard/commit/f6bb534fd916fe6877047a4836d1256cdbb27212): 可在 Agent 对话中按资料、卡片、薄弱项、错题或新卡组卷，也可随机抽题和仅练习。复习队列跳过暂停、归档和回收的卡片，学习热力图保留已有记录。
- [`f6bb534`](https://github.com/SuperQuail/QuailCard/commit/f6bb534fd916fe6877047a4836d1256cdbb27212): 学习助手可按章节或行范围生成问答、填空、单词和混合卡片，支持指定数量、难度和补充要求。重新生成时可查看差异并选择新增草稿，旧卡和复习历史会保留。
- [`77380eb`](https://github.com/SuperQuail/QuailCard/commit/77380ebbc4bd5feb428c4ac1b1b38d8b7feeb467): 学习进度按知识库自动保存，新会话可接着上次的主题继续。缩小引用范围后，后续对话、摘要和笔记只使用当前范围内的资料。
- [`ad74141`](https://github.com/SuperQuail/QuailCard/commit/ad7414181c95286b0d1f34f319c9c9c9e717dd6e): 在发送框输入 @ 即可搜索并引用笔记、单词组或目录。切换会话时保留引用草稿，发送前会核对目录中的最新文件。
- [`59e47d1`](https://github.com/SuperQuail/QuailCard/commit/59e47d1ac48c23ad611bfef06229d8529dd5608a): 学习 Agent 的消息操作栏新增快捷重新生成按钮和更多菜单，支持复制为 Markdown、复制为纯文本、引用这条消息、从任意消息创建新分支以及确认后删除单条消息。重新生成直接显示在行内操作栏中，保留原用户提问与附件；引用消息在发送框顶部展示预览并在发送后于气泡回显可点击回跳，删除消息保留已生成的笔记与卡片并自动维护授权边界和上下文状态。
- [`8c893ff`](https://github.com/SuperQuail/QuailCard/commit/8c893ffee21b91b87db6796414457032616adfd7): 选中 Agent 回复里的单词或段落即可查词、朗读、收词或翻译。翻译结果在选区旁显示，不会另发一条聊天消息。
- [`e2374a8`](https://github.com/SuperQuail/QuailCard/commit/e2374a872c5b4e7746b729e1d1e95604323a4176): 学习助手支持划选中文、英文和多段混合文本朗读，英文单词保留真人发音、查词和收词。笔记与学习助手共用悬浮播放器，可跟读原文、切段、调速和重试，每批最多朗读 6,000 字，余文可手动续读。
- [`69761c7`](https://github.com/SuperQuail/QuailCard/commit/69761c74648601b87eee94b76aa92589fa0ab485): 学习笔记支持长会话自动分批整理，聊天窗口已满也能使用。整理期间可以继续聊天，查看进度和脱敏的请求详情，失败后重试。再次整理时保留手动编辑的正文，保存后仍可撤销。
- [`ef006d3`](https://github.com/SuperQuail/QuailCard/commit/ef006d35f5a393d5579bbafa50d2ffaa5f27a739): 在输入框左下角查看用量、压缩上下文，或一键把本次学习整理成 Markdown 笔记。右上角的「记忆」支持查看和纠正学习记录、管理长期偏好。
- [`4faf71f`](https://github.com/SuperQuail/QuailCard/commit/4faf71f796459a6e2615efb418261c3f24c740d8): 展开工具调用可查看脱敏参数、执行结果和首次后续请求携带的数据，支持搜索、复制和对比上次参数。失败时自动展开，标明压缩、未发送和历史缺失。GPT 接口保留工具的可选参数，校验失败时给出修正提示并拦截重复的无效调用。
- [`7587636`](https://github.com/SuperQuail/QuailCard/commit/758763672db8ed54a666e07c45b9fe9ab6fe55d6): 学习 Agent 调用视频工具时若缺少 B 站登录或语音转写配置，会弹出引导窗口并可直接前往「设置 → 工具 → 视频转笔记」完成登录或补全配置，不再只返回一行错误。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 支持在原笔记和独立卡组中预览、批量增改、合并、拆分、移动及撤销卡片。卡片面板可暂停、归档和恢复回收站中的卡片，内置助手与 MCP 可按全文、来源和正式作答历史查询个人题库。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): `search_cards` 新增可选的同考点检索，默认仍按完整关键词搜索。助手或 MCP 调用方补充别名和同义问法，本地按字词重合度排序并返回命中依据，默认只查可复习卡片。检索不调用向量模型或额外联网，是否同考点由调用方结合原文判断，不自动合并。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 支持按笔记行范围关联卡片来源，查询时优先按现有块标记定位原文、标记过期来源，并列出尚未关联有效卡片的 Markdown 章节。移动卡片后保留原文快照，仅在有权读取原笔记时显示。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 助手和 MCP 查询卡片时可精简重复字段，分别选择来源定位和原文摘录。支持生成时标注原题、改写、拓展或未判定，也能在原笔记批量补标并撤销，保留原选区和复习记录。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 助手和 MCP 可按卡片、笔记、文件夹或日期查询正式复习次数、遗忘、作答耗时和调度指标。具体作答默认隐藏，题面变化会阻止旧答案被误记到新版卡片。
- [`526e880`](https://github.com/SuperQuail/QuailCard/commit/526e880cd47c22475446baa2ffffd9e977da25d6): 设置页不再在每行之间画发丝线，只在每个小节标题下保留一条，整页横线数量由行数降为小节数；鼠标悬停时用圆角底色标出当前行。外观页的界面主题、正文字号、阅读行宽与正文字体由下拉框改为分段选择，选项一眼可见、点一下生效。
- [`526e880`](https://github.com/SuperQuail/QuailCard/commit/526e880cd47c22475446baa2ffffd9e977da25d6): 设置按内容重新分为外观、Agent、笔记库、模型、学习五类：原「通用」拆成笔记库与学习，密码保护并入笔记库，视频转笔记归入 Agent 的工具小节；通用页不再展示「最近打开」列表。
- [`526e880`](https://github.com/SuperQuail/QuailCard/commit/526e880cd47c22475446baa2ffffd9e977da25d6): Agent 页里的工具与「视频转笔记」配置页改用设置页的分组行样式：组件状态、转写与截图、笔记与下载分成三个小节，复选框改为开关，返回栏与标题并排；长文本字段撑满内容列，其余控件统一宽度，组件名与模型说明去掉括号长文案。
- [`7587636`](https://github.com/SuperQuail/QuailCard/commit/758763672db8ed54a666e07c45b9fe9ab6fe55d6): 设置新增「工具」分类与「视频转笔记」配置页，集中管理 B 站登录、转写引擎、语音模型下载与组件路径，独立「视频转笔记」页面入口暂时隐藏。无字幕时默认转写引擎改为 DeepSeek 在线识别；登录态与头像本地缓存不再每次进入重复请求，设置页冗余的副标题与说明文案一并精简。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 内置助手和 MCP 更新独立卡组、单词组时可按卡片 ID 改写题干或单词，保留复习历史。未提交的页默认保留，也可归档或经明确确认后移入回收站。
- [`17b2412`](https://github.com/SuperQuail/QuailCard/commit/17b24129f896a832469bc268ed76c56f1c08ed63): 视频转笔记在无字幕转写时新增 DeepSeek 在线识别选项，可在设置中切换本地 Whisper 与 DeepSeek。在线识别把导出音频按 120 秒分片上传并还原时间轴，复用「设置 → 通用」的语音识别供应商；缓存按引擎区分，切换引擎不会复用旧转写。

### Bug Fixes

- [`4faf71f`](https://github.com/SuperQuail/QuailCard/commit/4faf71f796459a6e2615efb418261c3f24c740d8): 学习 Agent 完成目标后会在对话中给出最终总结。普通回复和实时输出会收起内部收据及成串的标识符，明确要求列出 ID 时仍会显示。
- [`4faf71f`](https://github.com/SuperQuail/QuailCard/commit/4faf71f796459a6e2615efb418261c3f24c740d8): 学习助手可关联连续提问、简短作答、复述和纠正，无需选中笔记。同一轮的不同知识点分开记录，重复内容自动去重。停止学习、切换主题或资料后不再沿用上一段问答，记录失败时会提示可修正的字段或缺少的依据。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 从习题或面试问答列表生成卡片时，默认沿用能识别的原题，保留条件、子问和选项。选区漏掉题干、漏选项或跨越多题时，助手会收到修正范围的提示。
- [`c41bb60`](https://github.com/SuperQuail/QuailCard/commit/c41bb60424ad4170f327912b2d9b27535d160661): 修复学习 Agent、复习卡片和笔记预览中多行公式被拆成标题和正文的问题，独占一行的等号现在能正常显示。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 修复打开、重扫知识库或保存独立卡组与单词组时，旧文档快照可能误删刚移入的卡片及复习历史、覆盖最新搜索内容的问题。
- [`25874f2`](https://github.com/SuperQuail/QuailCard/commit/25874f2404b2f6cc0541d54cdfcb677e88596ebe): 撤销单词组或独立卡组的缺页归档、删除操作时，按页面恢复原有的正常、暂停或归档状态，并保留最新学习记录。
- [`c1f1773`](https://github.com/SuperQuail/QuailCard/commit/c1f17734ba1a99ab9d12ae7dc2686b6daf2c58c6): 语音识别失败时在后端日志记录服务端错误原因、请求标识和录音参数，便于定位偶发的识别失败；界面提示保持不变。
- [`5ae4782`](https://github.com/SuperQuail/QuailCard/commit/5ae47826124956d1007d5b8c29d7c8c3c948e70d): 单词发音移除持续返回 403 的 Edge TTS 备用音源，仅保留有道真人录音；有道不可用时回退浏览器语音，中文与整句不再合成朗读。

### Performance

- [`a93d722`](https://github.com/SuperQuail/QuailCard/commit/a93d7222d71776b6e60d2e2b32c013dd9f2cdd10): 学习 Agent 将固定提示与动态资料分开，便于支持缓存的服务复用提示。统计输入用量时会区分缓存命中和写入，避免重复计算。

### Style

- [`4faf71f`](https://github.com/SuperQuail/QuailCard/commit/4faf71f796459a6e2615efb418261c3f24c740d8): 聊天和子任务中的工具调用默认只显示一行摘要，连续成功的同名调用可合并查看、逐次切换，失败时自动展开。参数、结果和发给 AI 的内容分别展示相关提示，搜索按需打开，原文、对比、摘要字段与全屏收进更多菜单。

**Full Changelog**: https://github.com/SuperQuail/QuailCard/compare/app-v0.8.0...app-v0.9.0
<!-- qegg:release:end -->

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
