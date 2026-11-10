---
type: build
scope: release
packages:
  quailcard: patch
---

Windows 安装包改为只提供 NSIS 安装器（`*-setup.exe`），不再生成 MSI；预发布版本号也不会再因为 WiX 的纯数字版本要求而打包失败。
