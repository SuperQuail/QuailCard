---
type: feat
scope: video
packages:
  quailcard: minor
---

视频转笔记在无字幕转写时新增 DeepSeek 在线识别选项，可在设置中切换本地 Whisper 与 DeepSeek。在线识别把导出音频按 120 秒分片上传并还原时间轴，复用「设置 → 通用」的语音识别供应商；缓存按引擎区分，切换引擎不会复用旧转写。
