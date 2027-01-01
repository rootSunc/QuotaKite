<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Una aplicación ligera para consultar las cuotas de Claude Code, Codex, Cursor y más.**

[![Versión](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![Licencia MIT](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Descargar para Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Descargar para Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | **Español**

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/es-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/es-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/es-dark.gif">
  <img src="docs/images/hero/es-light.gif" width="820" alt="QuotaKite compara las horas de reinicio de dos cuentas de Claude y muestra el desglose diario de tokens al pasar el cursor sobre una barra.">
</picture>

</div>

## Funciones principales

- **Bajo consumo de recursos** — Ambas aplicaciones son nativas y consultan las cuentas inactivas con menos frecuencia. En nuestra prueba, la versión para Mac usó **unos 15 MB** en reposo.
- **Avisos de uso** — El consumo se marca en naranja al llegar al 80 % y en rojo al 95 %. El morado indica que aún queda cuota y se reiniciará pronto.
- **Cuentas y reinicios** — Despliega una herramienta para comparar las cuotas, la hora local de reinicio y el tiempo restante de cada cuenta. Pasa el cursor sobre la hora para ver los segundos.
- **Consumo de tokens** — El gráfico de 14 días muestra los totales estimados de hoy y de los últimos 7 y 30 días. Pasa el cursor sobre una barra para ver los tokens nuevos y en caché de ese día por herramienta.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="Cuentas de Claude y Codex en macOS con la hora local de reinicio y el tiempo restante de cada cuota.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Gráfico de 14 días en Windows con los tokens totales, nuevos y en caché del día seleccionado por herramienta.">
</picture>
<br>
<sub>Reinicios por cuenta · Consumo diario de tokens por herramienta</sub>
</p>

## Instalación

- **macOS 14 o posterior** (Apple silicon o Intel) — Abre [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) y arrastra QuotaKite a Aplicaciones.
- **Windows 10 u 11** (64 bits) — Ejecuta [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe). No necesitas permisos de administrador ni instalar .NET por separado.

Abre QuotaKite desde la barra de menús o la bandeja del sistema. Si falta alguna herramienta, añádela desde **••• → Add Tool or Account**.

<details>
<summary>Avisos al abrir la aplicación por primera vez</summary>

- **macOS** — La aplicación aún no está certificada por Apple. Si se bloquea, ve a **Ajustes del Sistema → Privacidad y seguridad → Abrir igualmente**.
- **Windows** — El instalador no está firmado. Si aparece SmartScreen, selecciona **Más información → Ejecutar de todas formas**.

</details>

<details>
<summary>Compilar desde el código fuente</summary>

| Plataforma | Compilación | Pruebas |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 o posterior) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (SDK de .NET 10 o posterior) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

Ambas aplicaciones incluyen los mismos [iconos de los servicios](shared/ProviderIcons/) y el mismo [complemento de Claude Code](shared/claude-plugin/).

</details>

## Continuar una sesión de terminal con otra cuenta

1. Abre **••• → Terminal Auto-Switch** e instala la integración para Zsh o Bash en macOS, o para PowerShell en Windows (clientes `.exe` nativos).
2. Para cada herramienta, selecciona la cuenta predeterminada y al menos otra cuenta autorizada para recibir el mismo código, la conversación y los resultados de las herramientas.
3. Abre otra terminal y ejecuta `claude` o `codex` como de costumbre. Puedes quitar la integración desde el mismo menú.

Esta función experimental está desactivada de forma predeterminada. Si un turno falla por falta de cuota, QuotaKite elige la cuenta disponible con mayor porcentaje de cuota restante, reinicia la CLI oficial en la misma terminal y le pide que continúe desde una copia de la sesión. Cada cuenta se prueba una sola vez por ejecución. La CLI puede pedir confirmación y podrían perderse el texto sin enviar y los procesos en curso. Úsala solo si tu plan y tu organización permiten cambiar de cuenta.

## Herramientas compatibles

| Herramienta | Cuotas | Varias cuentas | Tokens |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 horas · Semanal | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 horas · Semanal | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | Semanal o mensual | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 horas · Semanal | ✓ | Gemini (escritorio) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | Mensual | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | Diaria · Semanal · Mensual | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | Mensual | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | Diaria · Mensual | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | Semanal · Mensual | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 horas · Semanal · Mensual | Claves de API | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | Solo CodeBuddy CLI | China / Global | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 horas · Semanal · Mensual | Claves de API | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 horas · Semanal · Mensual | Claves de API | — |

Mantén abierta la aplicación de escritorio de Antigravity para contar los tokens de Gemini. QuotaKite consulta los cambios en su servicio local. Pueden faltar conversaciones antiguas y se excluye el uso de la CLI.

Las cuotas dependen del plan. En los planes más recientes, Grok y Cursor comparten la cuota semanal. En los planes antiguos de Cursor, la cuota se restablece cada mes.

† Las herramientas marcadas y la detección de sesiones en Windows solo se han probado con datos de ejemplo.

## Privacidad

QuotaKite usa las sesiones abiertas en tus herramientas. No requiere registro, no recopila telemetría ni lee contraseñas o cookies del navegador.

Las claves de API se guardan en el llavero de macOS o en el Administrador de credenciales de Windows. Las credenciales solo se envían al proveedor correspondiente.

## Licencia

[MIT](LICENSE) © rootSunc.
