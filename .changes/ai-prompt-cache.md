---
type: perf
scope: ai
packages:
  quailcard: patch
---

学习 Agent 将固定提示与动态资料分开，便于支持缓存的服务复用提示。统计输入用量时会区分缓存命中和写入，避免重复计算。
