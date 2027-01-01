<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Una aplicación ligera para consultar las cuotas de Claude Code, Codex, Cursor y más.**

[![Versión](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![Licencia MIT](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Descargar para Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Descargar para Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
**Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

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

## Cambiar de cuenta en la terminal

Abre **••• → Settings → Integrations** e instala la integración para Zsh o Bash en macOS, o para PowerShell en Windows (clientes `.exe` nativos).

Si ya tenías la integración, pulsa **Update** y abre un terminal nuevo. Despliega la herramienta en el panel de cuotas y pulsa **Switch** junto a la cuenta que usarás en sesiones nuevas. Las sesiones abiertas y las aplicaciones de escritorio no cambian. Para restablecer la cuenta, elige **Settings → Accounts → Use CLI Default**.

El cambio manual funciona con `claude`, `codex`, `cursor-agent` (también `agent` si apunta a Cursor), `copilot` (cuentas de `gh`) y `agy`. Para Cursor Agent, haz clic también en **Connect** en **Integrations** para que las versiones de la CLI que requieren hooks de usuario puedan informar de los fallos.

Para OpenCode, añade varias claves API del mismo servicio en QuotaKite y elige la inicial con **Switch**. Ejecuta `opencode -m proveedor/modelo` con un modelo de tu plan. La CLI recibe las credenciales mediante variables de entorno. Usa solo clientes, complementos y proyectos de confianza.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### Cambiar de cuenta en una sesión en curso

En **Settings → Switching**, selecciona para cada herramienta la cuenta predeterminada y al menos otra cuenta autorizada para recibir el mismo código, la conversación y los resultados de las herramientas.

Tras elegir las cuentas, abre la herramienta desde la integración. Envía un mensaje y pulsa **Continue** junto a la cuenta de destino en el panel de cuotas. **After turn** espera al final del turno y puedes cancelar la solicitud mientras tanto. Si hay varias sesiones, elige una por proyecto e ID de proceso.

QuotaKite reinicia la CLI en el mismo terminal. Claude Code y Codex usan una copia de la conversación. Cursor Agent, Copilot y OpenCode reanudan la sesión por ID. Antigravity abre otra conversación y solicita leer la anterior. Puede pedir permiso. Podrías perder entradas sin enviar y procesos en segundo plano. La cuenta predeterminada se conserva.

### Continuar automáticamente con otra cuenta

En **Settings → Switching**, selecciona la cuenta predeterminada de la herramienta y al menos otra cuenta. Activa **Auto-switch at quota limit** para esa herramienta e iníciala en una terminal nueva. OpenCode Go, Kimi Code y GLM tienen controles independientes.

En **Switch order**, la opción predeterminada **Most quota left** elige la cuenta disponible con mayor porcentaje de cuota restante. Selecciona **Custom order** y usa las flechas para ordenar la lista por prioridad de arriba abajo. Las sesiones nuevas siguen empezando con la cuenta predeterminada. Se omiten las cuentas ya usadas en esa ejecución y aquellas con cuota desconocida o agotada.

Esta función experimental está desactivada de forma predeterminada. Al actualizar, cada herramienta conserva el ajuste anterior. Si la desactivas, se mantienen las cuentas seleccionadas, su orden y la reanudación manual. Si no se puede confirmar el agotamiento de la cuota o no hay otra cuenta disponible, la sesión sigue abierta. Úsala solo si tu plan y tu organización lo permiten.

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
