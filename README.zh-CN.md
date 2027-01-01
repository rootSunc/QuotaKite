<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**轻量级 AI 额度监控工具，支持 Claude Code、Codex、Cursor 等**

[![版本](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT 许可证](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[下载 Mac 版 (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[下载 Windows 版 (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | **简体中文** | [日本語](README.ja.md) | [한국어](README.ko.md) | [Español](README.es.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/zh-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/zh-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/zh-dark.gif">
  <img src="docs/images/hero/zh-light.gif" width="820" alt="展开 Claude 对比两个账户的额度和重置时间，再悬停在柱状图上查看单日 Token 明细。">
</picture>

</div>

## 功能特色

- **轻量低占用** — 两端均为原生应用，会降低非活跃账户的刷新频率。Mac 版实测空闲内存占用**约 15 MB**。
- **额度提醒** — 已用额度达到 80% 时显示橙色，达到 95% 时显示红色。紫色表示还有余量，但即将重置。
- **多账户对比** — 展开工具，对比各账户的额度、本地重置时刻和剩余时间。鼠标悬停在时间上，可查看精确到秒的重置时刻。
- **Token 趋势** — 查看近 14 天的趋势，以及今天、近 7 天和近 30 天的用量估算。悬停在柱子上，查看当天各工具的新增和缓存 Token 数。

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-zh-dark.png">
  <img src="docs/images/screenshots/accounts-zh-light.png" width="400" alt="macOS 上两个 Claude 账户和一个 Codex 账户的额度、重置时刻和剩余时间。">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-zh-dark.png">
  <img src="docs/images/screenshots/windows-zh-light.png" width="400" alt="Windows 上的近 14 天柱状图，选中一天后显示各工具的 Token 总量、新增量和缓存量。">
</picture>
<br>
<sub>各账户的重置时间 · 各工具的单日 Token 明细</sub>
</p>

## 安装

- **macOS 14 及以上**（Apple 芯片或 Intel）— 打开 [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)，将 QuotaKite 拖入「应用程序」。
- **Windows 10 或 11**（64 位）— 运行 [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)，无需管理员权限或另装 .NET。

从菜单栏或系统托盘打开 QuotaKite。找不到工具时，点击 **••• → 添加工具或账户**。

<details>
<summary>首次打开时遇到系统拦截</summary>

- **macOS** 应用尚未通过 Apple 公证。若被拦截，前往「系统设置 → 隐私与安全性 → 仍要打开」。
- **Windows** 安装包尚未签名。若出现 SmartScreen 提示，选择「更多信息 → 仍要运行」。

</details>

<details>
<summary>从源码构建</summary>

| 平台 | 构建 | 测试 |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 或更高版本) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK 或更高版本) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

两个平台共用一套[服务图标](shared/ProviderIcons/)和 [Claude Code 插件](shared/claude-plugin/)。

</details>

## 在终端中切换账户继续任务

1. 打开 **••• → 终端自动切换账户**，安装对应的 Shell 集成。macOS 支持 Zsh 和 Bash，Windows 支持 PowerShell（原生 `.exe` 客户端）。
2. 为每个工具勾选默认账户和至少一个其他账户。请确保所选账户都获准接收相同的代码、对话和工具输出。
3. 新开终端，照常运行 `claude` 或 `codex`。可在同一菜单移除集成。

此实验功能默认关闭。当一轮任务因额度用完而失败时，QuotaKite 会选取可用账户中剩余额度比例最高的一个，在原终端重启官方 CLI，并让它从会话副本继续执行。每次启动期间每个账户只尝试一次。客户端可能要求确认，未发送的输入和运行中的进程可能丢失。请仅在套餐和组织允许的情况下使用。

## 支持的工具

| 工具 | 额度 | 多账户 | Token 用量 |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 小时、每周 | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 小时、每周 | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | 每周或每月 | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 小时、每周 | ✓ | Gemini（桌面版） |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | 每月 | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | 每天、每周、每月 | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | 每月 | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | 每天、每月 | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | 每周、每月 | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 小时、每周、每月 | API 密钥 | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | 仅 CodeBuddy CLI | 国内 / 国际 | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 小时、每周、每月 | API 密钥 | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 小时、每周、每月 | API 密钥 | — |

统计 Gemini 用量时，请保持 Antigravity 桌面版运行。QuotaKite 通过本机服务获取新增用量，可能缺少部分历史记录。统计不含 CLI 用量。

额度取决于套餐。新套餐中，Grok 和 Cursor 共用每周额度。旧版 Cursor 套餐的额度每月重置。

† 标记的工具及 Windows 登录识别功能仅用示例数据测试过。

## 隐私

QuotaKite 沿用各工具的登录状态，无需注册，不收集遥测数据，也不读取密码或浏览器 Cookie。

API 密钥保存在 macOS 钥匙串或 Windows 凭据管理器中。登录凭据只发送给对应的服务商。

## 许可证

[MIT](LICENSE) © rootSunc
