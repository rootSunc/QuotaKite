<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**A lightweight AI quota monitor for Claude Code, Codex, Cursor and more.**

[![Release](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT license](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Download for Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Download for Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

**English** | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
[Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/en-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/en-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/en-dark.gif">
  <img src="docs/images/hero/en-light.gif" width="820" alt="QuotaKite compares reset times for two Claude accounts, then shows a daily token breakdown on hover.">
</picture>

</div>

## Features

- **Low overhead** — Both native apps refresh inactive accounts less often. The Mac app used **about 15 MB** at idle in our test.
- **Quota warnings** — Usage turns orange at 80% and red at 95%. Purple highlights unused quota that resets soon.
- **Accounts and resets** — Expand a tool to compare quotas, local reset times and countdowns across accounts. Hover over a reset time to see the exact second.
- **Token trends** — The 14-day chart shows estimated totals for today, the last 7 days and the last 30 days. Hover over a bar to see new and cached tokens by tool for that day.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="Local reset times and countdowns for two Claude accounts and one Codex account on macOS.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="A selected day on the 14-day Windows chart, with total, new and cached tokens by tool.">
</picture>
<br>
<sub>Reset times by account · Daily tokens by tool</sub>
</p>

## Install

- **macOS 14+** (Apple silicon or Intel) — Open [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) and drag QuotaKite to Applications.
- **Windows 10 or 11** (64-bit) — Run [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe). No admin rights or separate .NET installation required.

Open QuotaKite from the menu bar or system tray. If a tool is missing, choose **••• → Add Tool or Account**.

<details>
<summary>First launch warnings</summary>

- **macOS** — The app isn’t notarized. If blocked, go to **System Settings → Privacy & Security → Open Anyway**.
- **Windows** — The installer is unsigned. If SmartScreen appears, select **More info → Run anyway**.

</details>

<details>
<summary>Build from source</summary>

| Platform | Build | Test |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 or later) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK or later) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

Both apps bundle the same [provider icons](shared/ProviderIcons/) and [Claude Code plugin](shared/claude-plugin/).

</details>

## Switch accounts in the terminal

Open **••• → Settings → Integrations** and install the integration for Zsh or Bash on macOS, or PowerShell on Windows (native `.exe` clients).

If you installed an earlier integration, click **Update** and open a new terminal. In the quota panel expand a tool and click **Switch** next to the account to use for new sessions. Running sessions and desktop apps stay unchanged. Choose **Settings → Accounts → Use CLI Default** to reset.

Manual switching works with `claude`, `codex`, `cursor-agent` (also `agent` when it points to Cursor), `copilot` (accounts in `gh`) and `agy`. For Cursor Agent, also click **Connect** under **Integrations** so CLI versions that require user hooks can report failed turns.

For OpenCode, add API keys for the same service in QuotaKite and click **Switch** to select the first key. Run `opencode -m provider/model` using a model available on your plan. Only use trusted CLI installations, plugins and projects. The selected CLI receives credentials in its process environment.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### Continue a running session

In **Settings → Switching**, select the default account and at least one other account for each tool. Only select accounts authorized to receive the same code, conversation and tool output.

Launch the tool through the integration after selecting accounts. Once you send a prompt, click **Continue** beside the destination account in the quota panel. **After turn** queues the switch until the current turn ends. You can cancel while waiting. If several sessions are eligible, choose one by project and process ID.

QuotaKite restarts the CLI in the same terminal. Claude Code and Codex fork the conversation. Cursor Agent, Copilot and OpenCode resume the session by ID. Antigravity starts a new conversation and asks the agent to read the previous transcript. You may need to approve access. Unsent input and background processes may be lost. The default account stays the same.

### Automatically continue a session on another account

In **Settings → Switching**, select the default account and at least one other account for a tool. Turn on **Auto-switch at quota limit** for that tool and start it in a new terminal. OpenCode Go, Kimi Code and GLM have separate switches.

Under **Switch order**, **Most quota left** picks the eligible account with the highest percentage remaining. Choose **Custom order** and use the arrows to set priority from top to bottom. New sessions still start with the default account. QuotaKite skips accounts already used during this launch and accounts with unknown or exhausted quota.

This experimental feature is off by default. Upgrades keep your previous switch setting for each tool. Turning it off keeps the selected accounts, their order and manual continuation. If the limit cannot be confirmed or no account qualifies, the session stays open. Use only where your plan and organization permit account switching.

## Supported tools

| Tool | Quotas | Multiple accounts | Token usage |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5-hour · Weekly | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5-hour · Weekly | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | Weekly or monthly | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5-hour · Weekly | ✓ | Gemini (desktop) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | Monthly | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | Daily · Weekly · Monthly | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | Monthly | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | Daily · Monthly | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | Weekly · Monthly | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5-hour · Weekly · Monthly | API keys | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | CodeBuddy CLI only | China / Global | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5-hour · Weekly · Monthly | API keys | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5-hour · Weekly · Monthly | API keys | — |

Keep the Antigravity desktop app open to count Gemini tokens. QuotaKite checks its local service for changes. Older conversations may be missing, and CLI usage is excluded.

Quotas vary by plan. Grok and Cursor share a weekly quota on newer plans. Legacy Cursor plans reset monthly.

† We’ve tested the marked tools and Windows sign-in detection with sample data only.

## Privacy

QuotaKite uses your existing sign-ins. It requires no separate account, collects no telemetry and never reads passwords or browser cookies.

API keys are stored in macOS Keychain or Windows Credential Manager. Credentials go only to the corresponding provider.

## License

[MIT](LICENSE) © rootSunc.
