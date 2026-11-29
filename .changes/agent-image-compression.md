---
type: feat
scope: agent
packages:
  quailcard: minor
---

粘贴给 Agent 的大图不再直接拒绝：超过 5 MiB 的图片先按 2048 长边、逐步降质压缩成 WebP（或 JPEG），压到预算内再发送；压不下来才提示截取更小范围。截图里的文字优先保持清晰。
