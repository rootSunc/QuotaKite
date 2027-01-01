<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Claude Code、Codex、Cursor などの利用枠をまとめて確認できる軽量アプリ**

[![リリース](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT ライセンス](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Mac 版をダウンロード (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Windows 版をダウンロード (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | **日本語** | [한국어](README.ko.md) | [Español](README.es.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/ja-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/ja-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/ja-dark.gif">
  <img src="docs/images/hero/ja-light.gif" width="820" alt="Claude の 2 つのアカウントのリセット時刻を比較し、棒グラフにカーソルを合わせて 1 日分のトークン使用量の内訳を表示します。">
</picture>

</div>

## 主な機能

- **軽量設計** — どちらもネイティブアプリで、使っていないアカウントの更新頻度を抑えます。Mac 版のテストでは、待機時のメモリ使用量は **約 15 MB** でした。
- **利用枠の色分け** — 使用率が 80% に達するとオレンジ、95% で赤になります。紫は利用枠が残ったままリセットが近づいていることを示します。
- **複数アカウントの比較** — ツールを展開すると、アカウントごとの利用枠、リセット時刻（現地時間）、残り時間を比較できます。時刻にカーソルを合わせると秒まで表示されます。
- **トークン使用量の推移** — 過去 14 日間の推移と、今日、過去 7 日間、過去 30 日間の推定使用量を表示します。棒にカーソルを合わせると、その日の新規・キャッシュ分をツール別に確認できます。

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="macOS で Claude と Codex のアカウントごとに利用枠、リセット時刻、残り時間を表示。">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Windows の 14 日間のグラフで、選択した日のトークン総数と新規・キャッシュ分をツール別に表示。">
</picture>
<br>
<sub>アカウント別のリセット時刻 · ツール別の 1 日のトークン使用量</sub>
</p>

## インストール

- **macOS 14 以降**（Apple シリコンまたは Intel）では、[QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) を開いて QuotaKite を「アプリケーション」にドラッグします。
- **Windows 10 / 11**（64 ビット）では、[QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe) を実行します。管理者権限や .NET の別途インストールは不要です。

メニューバーまたはシステムトレイから QuotaKite を開きます。ツールが見つからない場合は **••• → Add Tool or Account** で追加します。

<details>
<summary>初回起動時に警告が表示された場合</summary>

- **macOS** — アプリは Apple の公証を受けていません。起動がブロックされた場合は「システム設定 → プライバシーとセキュリティ → このまま開く」を選びます。
- **Windows** — インストーラーは未署名です。SmartScreen が表示された場合は「詳細情報 → 実行」を選びます。

</details>

<details>
<summary>ソースからビルド</summary>

| プラットフォーム | ビルド | テスト |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 以降) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK 以降) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

両方のアプリに同じ[サービスのアイコン](shared/ProviderIcons/)と [Claude Code プラグイン](shared/claude-plugin/)が含まれます。

</details>

## ターミナルで別のアカウントに切り替えて続行する

1. **••• → Terminal Auto-Switch** からシェル連携をインストールします。macOS では Zsh と Bash、Windows では PowerShell（ネイティブの `.exe` クライアント）に対応しています。
2. ツールごとに既定のアカウントと、同じコード、会話、ツール出力を受け取る権限のある別のアカウントを 1 つ以上選びます。
3. 新しいターミナルを開き、通常どおり `claude` または `codex` を実行します。連携は同じメニューから解除できます。

この実験的機能は既定でオフです。利用上限に達して処理が失敗すると、QuotaKite は利用枠の残りの割合が最も大きい対象アカウントを選び、同じターミナルで公式 CLI を再起動して、セッションのコピーから続行するよう指示します。起動ごとに各アカウントを 1 回だけ試します。CLI で確認を求められる場合があります。未送信の入力や実行中のプロセスは失われることがあります。プランと組織が切り替えを許可している場合にのみご利用ください。

## 対応ツール

| ツール | 利用枠 | 複数アカウント | トークン使用量 |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 時間、週次 | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 時間、週次 | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | 週次または月次 | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 時間、週次 | ✓ | Gemini（デスクトップ版） |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | 月次 | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | 日次、週次、月次 | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | 月次 | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | 日次、月次 | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | 週次、月次 | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 時間、週次、月次 | API キー | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | CodeBuddy CLI のみ | 中国版 / 国際版 | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 時間、週次、月次 | API キー | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 時間、週次、月次 | API キー | — |

Gemini のトークンを集計するには、Antigravity のデスクトップ版を起動しておいてください。QuotaKite はローカルサービスに変更を問い合わせます。古い会話の一部は集計できない場合があります。CLI の使用量は含みません。

利用枠はプランによって異なります。新しいプランでは Grok と Cursor が週間枠を共有します。Cursor の旧プランでは利用枠が毎月リセットされます。

† 印のツールと Windows のサインイン検出機能は、サンプルデータでのみテストしています。

## プライバシー

QuotaKite は各ツールのログイン状態を利用します。登録は不要です。テレメトリを収集せず、パスワードやブラウザの Cookie も読み取りません。

API キーは macOS のキーチェーンまたは Windows の資格情報マネージャーに保存します。認証情報の送信先は該当のサービスに限られます。

## ライセンス

[MIT](LICENSE) © rootSunc.
