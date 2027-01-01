<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Une application légère pour suivre vos quotas d’IA sur Claude Code, Codex, Cursor et d’autres outils.**

[![Version](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![Licence MIT](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Télécharger pour Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Télécharger pour Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
[Español](README.es.md) | **Français** | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/fr-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/fr-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/fr-dark.gif">
  <img src="docs/images/hero/fr-light.gif" width="820" alt="QuotaKite compare les heures de renouvellement des quotas de deux comptes Claude, puis affiche le détail des tokens de la journée au survol d’une barre.">
</picture>

</div>

## Fonctionnalités

- **Faible consommation de ressources** — Les deux applications natives actualisent moins souvent les comptes inactifs. Lors de notre test, la version Mac utilisait **environ 15 Mo** de mémoire au repos.
- **Alertes de consommation** — L’indicateur passe à l’orange à 80 % du quota et au rouge à 95 %. Le violet signale qu’il vous reste du quota et que son renouvellement est imminent.
- **Comptes et renouvellements** — Développez la ligne d’un outil pour comparer les quotas, les heures locales de renouvellement et le temps restant pour chaque compte. Survolez une heure pour la voir à la seconde près.
- **Consommation de tokens** — Le graphique sur 14 jours indique aussi les totaux estimés pour aujourd’hui, les 7 derniers jours et les 30 derniers jours. Survolez une barre pour voir, par outil, les nouveaux tokens et les tokens en cache de la journée.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="Heure locale du renouvellement et temps restant pour deux comptes Claude et un compte Codex sous macOS.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Graphique sur 14 jours sous Windows. Pour le jour sélectionné, chaque outil affiche le total des tokens, les nouveaux tokens et ceux en cache.">
</picture>
<br>
<sub>Renouvellement des quotas par compte · Consommation quotidienne de tokens par outil</sub>
</p>

## Installation

- **macOS 14 ou version ultérieure** (puce Apple ou processeur Intel) — Ouvrez [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) et faites glisser QuotaKite dans le dossier Applications.
- **Windows 10 ou 11** (64 bits) — Exécutez [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe). Vous n’avez besoin ni de droits d’administrateur ni d’une installation séparée de .NET.

Ouvrez QuotaKite depuis la barre des menus ou la zone de notification. S’il manque un outil, choisissez **••• → Add Tool or Account**.

<details>
<summary>Avertissements au premier lancement</summary>

- **macOS** — L’application n’a pas encore été validée par le service de notarisation d’Apple. Si macOS bloque son ouverture, allez dans **Réglages Système → Confidentialité et sécurité → Ouvrir quand même**.
- **Windows** — Le programme d’installation n’est pas signé. Si SmartScreen s’affiche, sélectionnez **Informations complémentaires → Exécuter quand même**.

</details>

<details>
<summary>Compiler à partir du code source</summary>

| Plateforme | Compilation | Tests |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 ou version ultérieure) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (SDK .NET 10 ou version ultérieure) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

Les deux applications intègrent les mêmes [icônes de services](shared/ProviderIcons/) et le même [module d’extension Claude Code](shared/claude-plugin/).

</details>

## Changer de compte dans le terminal

Ouvrez **••• → Settings → Integrations** et installez l’intégration pour Zsh ou Bash sous macOS, ou pour PowerShell sous Windows (clients `.exe` natifs).

Si vous avez déjà installé l’intégration, cliquez sur **Update** et ouvrez un nouveau terminal. Développez l’outil dans le panneau des quotas et cliquez sur **Switch** à côté du compte à utiliser pour les prochaines sessions. Les sessions ouvertes et les applications de bureau restent inchangées. Pour revenir au compte initial, choisissez **Settings → Accounts → Use CLI Default**.

Le changement manuel fonctionne avec `claude`, `codex`, `cursor-agent` (également `agent` s’il pointe vers Cursor), `copilot` (comptes de `gh`) et `agy`. Pour Cursor Agent, cliquez aussi sur **Connect** dans **Integrations** pour que les versions de la CLI qui nécessitent des hooks utilisateur puissent signaler les échecs.

Pour OpenCode, ajoutez plusieurs clés API du même service dans QuotaKite et choisissez la première avec **Switch**. Lancez `opencode -m fournisseur/modèle` avec un modèle de votre forfait. La CLI reçoit les identifiants par des variables d’environnement. Utilisez uniquement des clients, extensions et projets de confiance.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### Changer de compte en cours de session

Dans **Settings → Switching**, sélectionnez pour chaque outil le compte par défaut et au moins un autre compte. Choisissez uniquement des comptes autorisés à recevoir le même code, la même conversation et les mêmes résultats des outils.

Après avoir choisi vos comptes, lancez l’outil via l’intégration. Envoyez un message puis cliquez sur **Continue** à côté du compte de destination dans le panneau des quotas. **After turn** attend la fin du tour en cours. Vous pouvez annuler entre-temps. Si plusieurs sessions sont disponibles, choisissez-en une par projet et identifiant de processus.

QuotaKite relance la CLI dans le même terminal. Claude Code et Codex utilisent une copie de la conversation. Cursor Agent, Copilot et OpenCode reprennent la session par son identifiant. Antigravity ouvre une conversation et demande à lire la précédente. Une confirmation peut être nécessaire. Les saisies non envoyées et les processus en arrière-plan peuvent être perdus. Le compte par défaut reste le même.

### Poursuivre automatiquement une session avec un autre compte

Dans **Settings → Switching**, sélectionnez le compte par défaut de l’outil et au moins un autre compte. Activez **Auto-switch at quota limit** pour cet outil et lancez-le dans un nouveau terminal. OpenCode Go, Kimi Code et GLM ont chacun leur propre réglage.

Dans **Switch order**, l’option par défaut **Most quota left** choisit le compte disponible dont le pourcentage de quota restant est le plus élevé. Sélectionnez **Custom order** et utilisez les flèches pour définir la priorité de haut en bas. Les nouvelles sessions commencent toujours avec le compte par défaut. Les comptes déjà utilisés depuis le lancement ou dont le quota est inconnu ou épuisé sont ignorés.

Cette fonction expérimentale est désactivée par défaut. À la mise à jour, chaque outil conserve le réglage précédent. La désactivation conserve les comptes sélectionnés, leur ordre et la reprise manuelle. Si l’épuisement du quota ne peut pas être confirmé ou si aucun autre compte n’est disponible, la session reste ouverte. Utilisez cette fonction uniquement si votre abonnement et votre organisation le permettent.

## Outils pris en charge

| Outil | Quotas | Plusieurs comptes | Consommation de tokens |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 h · Par semaine | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 h · Par semaine | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | Par semaine ou par mois | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 h · Par semaine | ✓ | Gemini (bureau) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | Par mois | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | Par jour · Par semaine · Par mois | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | Par mois | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | Par jour · Par mois | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | Par semaine · Par mois | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 h · Par semaine · Par mois | Clés API | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | CodeBuddy CLI uniquement | Chine / International | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 h · Par semaine · Par mois | Clés API | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 h · Par semaine · Par mois | Clés API | — |

Pour comptabiliser les tokens de Gemini, laissez l’application de bureau Antigravity ouverte. QuotaKite interroge son service local pour détecter les changements. Certaines conversations anciennes peuvent manquer. Le décompte exclut l’utilisation en ligne de commande.

Les quotas varient selon l’abonnement. Avec les offres récentes, Grok et Cursor partagent un quota hebdomadaire. Avec les anciennes offres de Cursor, le quota se renouvelle chaque mois.

† Nous avons testé les outils signalés et la détection des connexions sous Windows uniquement avec des données d’exemple.

## Confidentialité

QuotaKite utilise les sessions déjà ouvertes dans vos outils. Aucun compte supplémentaire n’est nécessaire. L’application ne collecte aucune donnée de télémétrie et ne lit ni vos mots de passe ni les cookies de votre navigateur.

Les clés API sont stockées dans le trousseau de macOS ou dans le Gestionnaire d’informations d’identification de Windows. Seul le fournisseur concerné reçoit vos identifiants.

## Licence

[MIT](LICENSE) © rootSunc.
