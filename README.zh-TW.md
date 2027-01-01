<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**輕量的 AI 額度監控工具，支援 Claude Code、Codex、Cursor 等服務。**

[![版本](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT 授權條款](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[下載 Mac 版 (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[下載 Windows 版 (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | **繁體中文** | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
[Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/zh-TW-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/zh-TW-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/zh-TW-dark.gif">
  <img src="docs/images/hero/zh-TW-light.gif" width="820" alt="QuotaKite 比較兩個 Claude 帳號的額度重設時間。將游標移到長條圖上，即可查看單日 Token 用量明細。">
</picture>

</div>

## 主要功能

- **資源用量低** — 兩個版本都是原生應用程式，會降低閒置帳號的更新頻率。實測 Mac 版閒置時的記憶體用量**約為 15 MB**。
- **額度提醒** — 用量達 80% 時顯示橘色，達 95% 時顯示紅色。紫色表示額度還沒用完，但即將重設。
- **比較多個帳號** — 展開工具即可比較各帳號的額度、當地重設時間與倒數計時。將游標移到重設時間上，即可查看秒數。
- **Token 用量趨勢** — 圖表顯示近 14 天的趨勢，以及今天、近 7 天和近 30 天的預估用量。將游標移到長條上，即可查看當天各工具的新增和快取 Token 數。

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="macOS 上兩個 Claude 帳號和一個 Codex 帳號的額度重設時間（當地時間）與倒數計時。">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Windows 上的 14 天用量圖表，列出所選日期各工具的 Token 總數、新增數和快取數。">
</picture>
<br>
<sub>各帳號的額度重設時間 · 各工具的單日 Token 用量</sub>
</p>

## 安裝

- **macOS 14 以上版本**（Apple 晶片或 Intel）— 開啟 [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)，將 QuotaKite 拖曳到「應用程式」資料夾。
- **Windows 10 或 11**（64 位元）— 執行 [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)，不需要系統管理員權限，也不用另外安裝 .NET。

從選單列或系統匣開啟 QuotaKite。如果找不到某個工具，請選擇 **••• → Add Tool or Account**。

<details>
<summary>首次開啟時的系統警告</summary>

- **macOS** — 應用程式尚未通過 Apple 公證。若系統阻擋開啟，請前往「系統設定 → 隱私權與安全性 → 強制打開」。
- **Windows** — 安裝程式尚未簽署。若出現 SmartScreen 警告，請選擇「其他資訊 → 仍要執行」。

</details>

<details>
<summary>從原始碼建置</summary>

| 平台 | 建置 | 測試 |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 以上版本) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK 以上版本) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

兩個版本都內含相同的[服務圖示](shared/ProviderIcons/)和 [Claude Code 外掛程式](shared/claude-plugin/)。

</details>

## 在終端機中切換帳號

開啟 **••• → Settings → Integrations**，安裝適用的 Shell 整合功能。macOS 支援 Zsh 和 Bash，Windows 支援 PowerShell（原生 `.exe` 用戶端）。

若已安裝舊版整合功能，請按 **Update** 並開啟新的終端機。在額度面板展開工具，按一下目標帳號旁的 **Switch**，下次啟動時即會生效。執行中的工作階段和桌面應用程式不受影響。選擇 **Settings → Accounts → Use CLI Default** 可還原預設值。

手動切換支援 `claude`、`codex`、`cursor-agent`（也支援指向 Cursor 的 `agent`）、`copilot`（使用 `gh` 帳號）和 `agy`。使用 Cursor Agent 時，請在 **Integrations** 中按一下 **Connect**，讓需要使用者掛鉤的 CLI 版本回報工作失敗。

使用 OpenCode 時，請在 QuotaKite 加入同一服務的多把 API 金鑰，按 **Switch** 選擇初始金鑰，再執行 `opencode -m 服務/模型` 啟動方案內可用的模型。所選 CLI 會透過程序環境變數接收憑證，請只在可信賴的 CLI、外掛程式及專案中使用。

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### 手動切換執行中的工作階段

在 **Settings → Switching** 中，為每個工具勾選預設帳號和至少一個其他帳號。請確認所有勾選的帳號都有權接收相同的程式碼、對話和工具輸出。

勾選帳號後，透過終端機整合功能啟動工具。送出第一則訊息後，在額度面板按一下目標帳號旁的 **Continue**。若仍在執行，按 **After turn** 可等到這一輪結束再切換，等待期間可取消。如果有多個工作階段，請依專案及處理程序識別碼選擇。

QuotaKite 會在原終端機重新啟動 CLI。Claude Code 和 Codex 使用對話副本，Cursor Agent、Copilot 和 OpenCode 依工作階段 ID 恢復。Antigravity 會建立新對話並請求讀取先前的對話紀錄，可能需要您確認。未送出的輸入和背景程序可能遺失。預設帳號維持不變。

### 自動切換帳號以繼續工作

在 **Settings → Switching** 中勾選某個工具的預設帳號和至少一個其他帳號，開啟該工具的 **Auto-switch at quota limit**，再開啟新的終端機啟動工具。OpenCode Go、Kimi Code 和 GLM 可分別設定。

在 **Switch order** 中，預設的 **Most quota left** 會選擇剩餘額度比例最高的可用帳號。選擇 **Custom order** 後，使用上下箭頭調整優先順序。新工作階段仍使用預設帳號，額度用完後會由上而下選擇，略過本次啟動已用過、額度不明或已用完的帳號。

這項實驗功能預設為關閉。升級時，各工具會沿用原本總開關的狀態。關閉某個工具的自動切換會保留已選帳號、順序和手動接續功能。若無法確認額度用完或找不到可用帳號，原工作階段會保持開啟。請只在訂閱方案和所屬組織都允許時使用。

## 支援的工具

| 工具 | 額度 | 多帳號 | Token 用量 |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 小時、每週 | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 小時、每週 | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | 每週或每月 | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 小時、每週 | ✓ | Gemini（桌面版） |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | 每月 | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | 每日、每週、每月 | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | 每月 | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | 每日、每月 | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | 每週、每月 | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 小時、每週、每月 | API 金鑰 | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | 僅限 CodeBuddy CLI | 中國 / 國際 | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 小時、每週、每月 | API 金鑰 | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 小時、每週、每月 | API 金鑰 | — |

若要統計 Gemini 的 Token 用量，請讓 Antigravity 桌面版保持開啟。QuotaKite 會透過它的本機服務檢查用量變化。統計資料可能缺少部分舊對話，且不包含 CLI 用量。

額度依訂閱方案而異。新方案中的 Grok 和 Cursor 共用每週額度，舊版 Cursor 方案的額度則每月重設。

† 標有此符號的工具及 Windows 登入偵測功能僅使用範例資料測試過。

## 隱私權

QuotaKite 沿用各工具的登入狀態，無須另外註冊帳號。應用程式不會收集遙測資料，也不會讀取密碼或瀏覽器 Cookie。

API 金鑰儲存在 macOS「鑰匙圈」或 Windows「認證管理員」中。登入憑證只會傳送給對應的服務供應商。

## 授權條款

[MIT](LICENSE) © rootSunc
