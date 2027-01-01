<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Claude Code, Codex, Cursor 등의 사용 한도를 한눈에 보여 주는 가벼운 앱**

[![릴리스](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT 라이선스](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Mac용 다운로드 (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Windows용 다운로드 (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | **한국어**<br>
[Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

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

## 터미널에서 계정 전환하기

**••• → Settings → Integrations**에서 셸 연동을 설치합니다. macOS에서는 Zsh와 Bash를, Windows에서는 PowerShell(네이티브 `.exe` 클라이언트)을 지원합니다.

이전 버전의 연동을 설치했다면 **Update**를 누르고 새 터미널을 엽니다. 할당량 패널에서 도구를 펼치고 원하는 계정 옆의 **Switch**를 누르면 다음 실행부터 적용됩니다. 실행 중인 세션과 데스크톱 앱에는 영향이 없습니다. **Settings → Accounts → Use CLI Default**에서 기본값으로 되돌릴 수 있습니다.

`claude`, `codex`, `cursor-agent`(Cursor를 가리키는 `agent` 포함), `copilot`(`gh` 계정), `agy`에서 수동 전환이 가능합니다. Cursor Agent를 사용하는 경우 **Integrations**에서 **Connect**도 클릭하세요. 사용자 훅이 필요한 CLI 버전에서도 작업 실패를 감지할 수 있습니다.

OpenCode는 QuotaKite에 같은 서비스의 API 키를 여러 개 추가하고 **Switch**로 첫 번째 키를 선택한 후 `opencode -m 공급자/모델` 명령으로 요금제에서 지원하는 모델을 실행하세요. 선택한 CLI에 환경 변수로 인증 정보가 전달되므로 신뢰할 수 있는 CLI, 플러그인 및 프로젝트에서만 사용하세요.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### 실행 중인 세션에서 계정 전환하기

**Settings → Switching**에서 도구마다 기본 계정과 동일한 코드, 대화 및 도구 출력을 받을 권한이 있는 다른 계정을 하나 이상 선택합니다.

계정을 선택한 후 셸 연동을 통해 도구를 시작합니다. 첫 메시지를 보낸 후 사용량 패널에서 대상 계정 옆의 **Continue**를 클릭합니다. 처리 중에는 **After turn**을 눌러 현재 턴이 끝날 때 전환할 수 있습니다. 기다리는 동안 취소할 수 있습니다. 세션이 여러 개라면 프로젝트와 프로세스 ID로 선택합니다.

QuotaKite는 같은 터미널에서 CLI를 다시 시작합니다. Claude Code와 Codex는 대화 사본을 사용하고 Cursor Agent, Copilot, OpenCode는 세션 ID로 재개합니다. Antigravity는 새 대화에서 이전 대화 기록을 읽으며 승인이 필요할 수 있습니다. 전송하지 않은 입력과 백그라운드 프로세스가 사라질 수 있습니다. 기본 계정은 유지됩니다.

### 다른 계정으로 자동 전환하여 작업 이어가기

**Settings → Switching**에서 도구의 기본 계정과 다른 계정을 하나 이상 선택합니다. 해당 도구의 **Auto-switch at quota limit**를 켜고 새 터미널에서 실행하세요. OpenCode Go, Kimi Code, GLM은 각각 설정할 수 있습니다.

**Switch order**의 기본값인 **Most quota left**는 남은 사용량 비율이 가장 높은 계정을 선택합니다. **Custom order**를 선택한 뒤 위아래 화살표로 우선순위를 정할 수 있습니다. 새 세션은 기본 계정으로 시작하며 한도에 도달하면 목록 위에서부터 선택합니다. 이번 실행 중 이미 사용한 계정과 잔여량이 없거나 확인되지 않는 계정은 건너뜁니다.

이 실험 기능은 기본적으로 꺼져 있습니다. 업데이트하면 각 도구에 이전 설정이 적용됩니다. 자동 전환을 꺼도 계정 선택과 순서가 유지되고 수동으로 이어갈 수 있습니다. 한도 도달을 확인할 수 없거나 전환할 계정이 없으면 기존 세션을 열어 둡니다. 요금제와 조직에서 허용할 때만 사용하세요.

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
