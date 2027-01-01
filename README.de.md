<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Eine schlanke App, mit der du die Nutzungslimits von Claude Code, Codex, Cursor und weiteren KI-Tools im Blick behältst.**

[![Version](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![MIT-Lizenz](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Download für Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Download für Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
[Español](README.es.md) | [Français](README.fr.md) | **Deutsch** | [Português (Brasil)](README.pt-BR.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/de-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/de-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/de-dark.gif">
  <img src="docs/images/hero/de-light.gif" width="820" alt="QuotaKite vergleicht die Rücksetzzeiten zweier Claude-Konten. Beim Zeigen auf einen Balken erscheint der Token-Verbrauch des Tages.">
</picture>

</div>

## Funktionen

- **Geringer Ressourcenverbrauch** — Beide nativen Apps aktualisieren inaktive Konten seltener. In unserem Test belegte die Mac-App im Leerlauf **etwa 15 MB** Arbeitsspeicher.
- **Warnungen bei knappen Kontingenten** — Die Anzeige wird bei 80 % Auslastung orange und bei 95 % rot. Violett bedeutet, dass noch Kontingent übrig ist und das Limit bald zurückgesetzt wird.
- **Konten vergleichen** — Klappe ein Tool auf, um die Kontingente, die Rücksetzzeiten in deiner Zeitzone und die verbleibende Zeit für alle Konten zu vergleichen. Bewege den Mauszeiger über eine Uhrzeit, um sie sekundengenau zu sehen.
- **Token-Verbrauch** — Das 14-Tage-Diagramm zeigt auch den geschätzten Gesamtverbrauch für heute, die letzten 7 Tage und die letzten 30 Tage. Zeige auf einen Balken, um die neuen und zwischengespeicherten Tokens dieses Tages pro Tool zu sehen.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="Lokale Rücksetzzeiten und verbleibende Zeit für zwei Claude-Konten und ein Codex-Konto unter macOS.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="14-Tage-Diagramm unter Windows mit der Gesamtzahl der Tokens sowie den neuen und zwischengespeicherten Tokens je Tool für den ausgewählten Tag.">
</picture>
<br>
<sub>Rücksetzzeiten pro Konto · Täglicher Token-Verbrauch pro Tool</sub>
</p>

## Installation

- **macOS 14 oder neuer** (Apple-Chip oder Intel) — Öffne [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) und ziehe QuotaKite in den Ordner „Programme“.
- **Windows 10 oder 11** (64 Bit) — Führe [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe) aus. Du brauchst weder Administratorrechte noch eine separate .NET-Installation.

Öffne QuotaKite über die Menüleiste oder den Infobereich der Taskleiste. Fehlt ein Tool, wähle **••• → Add Tool or Account**.

<details>
<summary>Warnungen beim ersten Start</summary>

- **macOS** — Die App wurde noch nicht von Apple notarisiert. Wenn macOS den Start blockiert, wähle **Systemeinstellungen → Datenschutz & Sicherheit → Dennoch öffnen**.
- **Windows** — Das Installationsprogramm ist nicht signiert. Wenn SmartScreen eine Warnung anzeigt, wähle **Weitere Informationen → Trotzdem ausführen**.

</details>

<details>
<summary>Aus dem Quellcode erstellen</summary>

| Plattform | Erstellen | Testen |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 oder neuer) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (.NET 10 SDK oder neuer) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

Beide Apps enthalten dieselben [Anbietersymbole](shared/ProviderIcons/) und dasselbe [Plugin für Claude Code](shared/claude-plugin/).

</details>

## Konto im Terminal wechseln

Öffne **••• → Settings → Integrations** und installiere die Integration für Zsh oder Bash unter macOS bzw. für PowerShell unter Windows (native `.exe`-Clients).

Bei einer älteren Integration klicke auf **Update** und öffne ein neues Terminal. Klappe das Tool in der Kontingentübersicht auf und wähle mit **Switch** das Konto für neue Sitzungen. Laufende Sitzungen und Desktop-Apps bleiben unverändert. Mit **Settings → Accounts → Use CLI Default** stellst du den Standard wieder her.

Der manuelle Wechsel funktioniert mit `claude`, `codex`, `cursor-agent` (auch `agent`, wenn es auf Cursor verweist), `copilot` (Konten aus `gh`) und `agy`. Klicke für Cursor Agent unter **Integrations** auch auf **Connect**, damit CLI-Versionen, die Benutzer-Hooks benötigen, fehlgeschlagene Anfragen melden können.

Für OpenCode fügst du in QuotaKite mehrere API-Schlüssel desselben Dienstes hinzu. Wähle mit **Switch** den ersten Schlüssel und starte `opencode -m Anbieter/Modell` mit einem Modell aus deinem Tarif. Die CLI erhält Zugangsdaten über Umgebungsvariablen. Nutze nur vertrauenswürdige Clients, Plugins und Projekte.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### Konto während einer Sitzung wechseln

Wähle unter **Settings → Switching** für jedes Tool das Standardkonto und mindestens ein weiteres Konto aus. Alle ausgewählten Konten müssen denselben Code, denselben Gesprächsverlauf und dieselben Tool-Ausgaben empfangen dürfen.

Starte nach der Kontoauswahl das Tool über die Integration. Sende eine Nachricht und klicke in der Kontingentübersicht neben dem Zielkonto auf **Continue**. Mit **After turn** wartest du bis zum Ende der laufenden Anfrage. Bis dahin kannst du den Wechsel abbrechen. Bei mehreren Sitzungen wählst du anhand von Projekt und Prozess-ID aus.

QuotaKite startet die CLI im selben Terminal neu. Claude Code und Codex verwenden eine Kopie des Gesprächs. Cursor Agent, Copilot und OpenCode setzen die Sitzung anhand ihrer ID fort. Antigravity startet ein neues Gespräch und fordert das vorherige Protokoll an. Eine Bestätigung kann erforderlich sein. Ungesendete Eingaben und Hintergrundprozesse können verloren gehen. Das Standardkonto bleibt gleich.

### Sitzung automatisch mit einem anderen Konto fortsetzen

Wähle unter **Settings → Switching** für ein Tool das Standardkonto und mindestens ein weiteres Konto aus. Aktiviere **Auto-switch at quota limit** für dieses Tool und starte es in einem neuen Terminal. OpenCode Go, Kimi Code und GLM haben eigene Schalter.

Unter **Switch order** wählt **Most quota left** standardmäßig das verfügbare Konto mit dem höchsten prozentualen Restkontingent. Mit **Custom order** legst du die Reihenfolge mit den Pfeilen von oben nach unten fest. Neue Sitzungen beginnen weiterhin mit dem Standardkonto. Bereits bei diesem Start genutzte Konten sowie Konten mit unbekanntem oder erschöpftem Kontingent werden übersprungen.

Die experimentelle Funktion ist standardmäßig deaktiviert. Beim Update übernimmt jedes Tool die bisherige Einstellung. Wenn du sie für ein Tool deaktivierst, bleiben Kontoauswahl, Reihenfolge und manuelles Fortsetzen erhalten. Ist das Limit nicht bestätigt oder kein Konto verfügbar, bleibt die Sitzung geöffnet. Nutze die Funktion nur, wenn dein Tarif und deine Organisation den Kontowechsel erlauben.

## Unterstützte Tools

| Tool | Kontingente | Mehrere Konten | Token-Verbrauch |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 Stunden · Wöchentlich | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 Stunden · Wöchentlich | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | Wöchentlich oder monatlich | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 Stunden · Wöchentlich | ✓ | Gemini (Desktop) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | Monatlich | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | Täglich · Wöchentlich · Monatlich | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | Monatlich | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | Täglich · Monatlich | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | Wöchentlich · Monatlich | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 Stunden · Wöchentlich · Monatlich | API-Schlüssel | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | Nur CodeBuddy CLI | China / Global | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 Stunden · Wöchentlich · Monatlich | API-Schlüssel | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 Stunden · Wöchentlich · Monatlich | API-Schlüssel | — |

Lass die Desktop-App von Antigravity geöffnet, damit QuotaKite die Gemini-Tokens zählen kann. QuotaKite fragt den lokalen Dienst der App nach Änderungen ab. Ältere Unterhaltungen können fehlen. Die Nutzung über die CLI wird nicht mitgezählt.

Die Kontingente hängen vom Tarif ab. In neueren Tarifen teilen sich Grok und Cursor ein wöchentliches Kontingent. Bei älteren Cursor-Tarifen wird das Limit monatlich zurückgesetzt.

† Die gekennzeichneten Tools und die Erkennung von Anmeldungen unter Windows haben wir nur mit Beispieldaten getestet.

## Datenschutz

QuotaKite nutzt deine bestehenden Anmeldungen. Du brauchst kein zusätzliches Konto. Die App erfasst keine Telemetriedaten und liest weder Passwörter noch Browser-Cookies aus.

API-Schlüssel werden im macOS-Schlüsselbund oder in der Windows-Anmeldeinformationsverwaltung gespeichert. Anmeldedaten gehen nur an den jeweiligen Anbieter.

## Lizenz

[MIT](LICENSE) © rootSunc.
