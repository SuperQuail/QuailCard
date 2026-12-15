---
type: fix
scope: voice
packages:
  quailcard: patch
---

单词发音移除持续返回 403 的 Edge TTS 备用音源，仅保留有道真人录音；有道不可用时回退浏览器语音，中文与整句不再合成朗读。
