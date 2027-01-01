<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Claude Code, Codex, Cursor 등의 사용 한도를 한눈에 보여 주는 가벼운 앱**

[![릴리스](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT 라이선스](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Mac용 다운로드 (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Windows용 다운로드 (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | **한국어** | [Español](README.es.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/ko-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/ko-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/ko-dark.gif">
  <img src="docs/images/hero/ko-light.gif" width="820" alt="Claude 계정 두 개의 초기화 시각을 비교한 뒤 막대에 마우스를 올려 하루 동안의 토큰 사용 내역을 확인합니다.">
</picture>

</div>

## 주요 기능

- **낮은 리소스 사용량** — 두 플랫폼 모두 네이티브 앱으로 동작하며 사용하지 않는 계정은 갱신 주기를 늘립니다. Mac에서 측정한 대기 중 메모리 사용량은 **약 15 MB**였습니다.
- **한도 표시** — 사용률이 80%에 도달하면 주황색, 95%에 도달하면 빨간색으로 표시됩니다. 보라색은 한도가 남아 있지만 곧 초기화된다는 뜻입니다.
- **여러 계정 비교** — 도구를 펼치면 계정별 한도와 현지 시간 기준 초기화 시각, 남은 시간을 비교할 수 있습니다. 시각에 마우스를 올리면 초 단위까지 표시됩니다.
- **토큰 사용 추이** — 최근 14일간의 추이와 오늘, 최근 7일, 최근 30일의 예상 사용량을 보여 줍니다. 막대에 마우스를 올리면 그날의 신규 토큰과 캐시 토큰 수를 도구별로 볼 수 있습니다.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="macOS에서 Claude와 Codex의 계정별 사용 한도와 초기화 시각, 남은 시간을 비교하는 화면.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Windows에서 14일 그래프의 막대를 선택하면 해당 날짜의 전체 토큰, 신규 토큰, 캐시 토큰 수가 도구별로 표시됩니다.">
</picture>
<br>
<sub>계정별 초기화 시각 · 도구별 일일 토큰 사용량</sub>
</p>

## 설치

- **macOS 14 이상**(Apple Silicon 또는 Intel)에서 [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) 파일을 열고 QuotaKite를 응용 프로그램 폴더로 드래그하세요.
- **Windows 10 또는 11**(64비트)에서 [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe) 파일을 실행하세요. 관리자 권한이나 별도의 .NET 설치는 필요 없습니다.

메뉴 막대나 시스템 트레이에서 QuotaKite를 여세요. 도구가 보이지 않으면 **••• → Add Tool or Account**에서 추가하세요.

<details>
<summary>처음 실행할 때 경고가 표시되는 경우</summary>

- **macOS** — 아직 Apple 공증을 받지 않은 앱입니다. 실행이 차단되면 **시스템 설정 → 개인정보 보호 및 보안 → 그래도 열기**를 선택하세요.
- **Windows** — 설치 프로그램에 코드 서명이 없습니다. SmartScreen이 표시되면 **추가 정보 → 실행**을 선택하세요.

</details>

<details>
<summary>소스에서 빌드하기</summary>

| 플랫폼 | 빌드 | 테스트 |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 이상) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK 이상) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

두 앱 모두 동일한 [서비스 아이콘](shared/ProviderIcons/)과 [Claude Code 플러그인](shared/claude-plugin/)을 포함합니다.

</details>

## 터미널에서 다른 계정으로 작업 이어가기

1. **••• → Terminal Auto-Switch**에서 셸 연동을 설치합니다. macOS에서는 Zsh와 Bash를, Windows에서는 PowerShell(네이티브 `.exe` 클라이언트)을 지원합니다.
2. 도구마다 기본 계정과 동일한 코드, 대화 및 도구 출력을 받을 권한이 있는 다른 계정을 하나 이상 선택합니다.
3. 새 터미널에서 평소처럼 `claude` 또는 `codex`를 실행합니다. 같은 메뉴에서 연동을 제거할 수 있습니다.

이 실험 기능은 기본적으로 꺼져 있습니다. 사용 한도에 도달해 작업이 실패하면 QuotaKite는 남은 사용량 비율이 가장 높은 계정을 선택하고 같은 터미널에서 공식 CLI를 다시 시작해 세션 사본으로 작업을 이어가도록 요청합니다. 실행할 때마다 각 계정을 한 번씩만 시도합니다. CLI에서 확인을 요청할 수 있으며, 전송하지 않은 입력과 실행 중인 프로세스는 사라질 수 있습니다. 요금제와 조직에서 계정 전환을 허용할 때만 사용하세요.

## 지원 도구

| 도구 | 사용 한도 | 여러 계정 | 토큰 사용량 |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5시간 · 주간 | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5시간 · 주간 | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | 주간 또는 월간 | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5시간 · 주간 | ✓ | Gemini(데스크톱) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | 월간 | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | 일간 · 주간 · 월간 | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | 월간 | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | 일간 · 월간 | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | 주간 · 월간 | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5시간 · 주간 · 월간 | API 키 | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | CodeBuddy CLI만 지원 | 중국 / 글로벌 | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5시간 · 주간 · 월간 | API 키 | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5시간 · 주간 · 월간 | API 키 | — |

Gemini 토큰을 집계하려면 Antigravity 데스크톱 앱을 열어 두세요. QuotaKite는 로컬 서비스에서 변경 사항을 확인합니다. 이전 대화 일부가 누락될 수 있으며 CLI 사용량은 포함하지 않습니다.

사용 한도는 요금제에 따라 다릅니다. 새 요금제에서는 Grok과 Cursor가 주간 한도를 공유합니다. 기존 Cursor 요금제에서는 한도가 매월 초기화됩니다.

† 표시가 있는 도구와 Windows 로그인 감지 기능은 샘플 데이터로만 테스트했습니다.

## 개인정보 보호

QuotaKite는 각 도구의 기존 로그인 정보를 사용합니다. 별도 가입이 필요 없으며 원격 측정 데이터를 수집하거나 비밀번호와 브라우저 쿠키를 읽지 않습니다.

API 키는 macOS 키체인 또는 Windows 자격 증명 관리자에 저장합니다. 인증 정보는 해당 서비스로만 전송합니다.

## 라이선스

[MIT](LICENSE) © rootSunc.
