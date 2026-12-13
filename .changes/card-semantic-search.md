---
type: feat
scope: cards
packages:
  quailcard: minor
---

`search_cards` 新增可选的同考点检索，默认仍按完整关键词搜索。助手或 MCP 调用方补充别名和同义问法，本地按字词重合度排序并返回命中依据，默认只查可复习卡片。检索不调用向量模型或额外联网，是否同考点由调用方结合原文判断，不自动合并。
