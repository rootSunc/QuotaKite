<div align="center">

# <img src="docs/images/icon.png" width="60" align="absmiddle" alt=""> QuotaKite

**Um aplicativo leve para acompanhar suas cotas de IA no Claude Code, no Codex, no Cursor e em outras ferramentas.**

[![Versão](https://img.shields.io/github/v/release/rootSunc/QuotaKite?style=flat-square&color=ff9429&label=)](https://github.com/rootSunc/QuotaKite/releases/latest)
[![macOS](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/macos.yml?branch=main&style=flat-square&label=macOS)](https://github.com/rootSunc/QuotaKite/actions/workflows/macos.yml)
[![Windows](https://img.shields.io/github/actions/workflow/status/rootSunc/QuotaKite/windows.yml?branch=main&style=flat-square&label=Windows)](https://github.com/rootSunc/QuotaKite/actions/workflows/windows.yml)
[![Licença MIT](https://img.shields.io/badge/MIT-40d16b?style=flat-square)](LICENSE)

**[Baixar para Mac (.dmg)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg)** · **[Baixar para Windows (.exe)](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe)**

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md)<br>
[Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | **Português (Brasil)**

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/images/hero/pt-BR-dark.png">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/hero/pt-BR-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero/pt-BR-dark.gif">
  <img src="docs/images/hero/pt-BR-light.gif" width="820" alt="O QuotaKite compara os horários de renovação das cotas de duas contas do Claude e mostra o consumo diário de tokens ao passar o cursor sobre uma barra.">
</picture>

</div>

## Recursos

- **Baixo consumo de recursos** — Os dois aplicativos são nativos e atualizam as contas inativas com menos frequência. Em nosso teste, a versão para Mac usou **cerca de 15 MB** de memória em repouso.
- **Alertas de consumo** — O indicador fica laranja quando você usa 80% da cota e vermelho quando chega a 95%. A cor roxa indica que ainda há saldo e que a cota será renovada em breve.
- **Contas e renovações** — Expanda uma ferramenta para comparar a cota, o horário local de renovação e o tempo restante de cada conta. Passe o cursor sobre um horário para ver os segundos.
- **Consumo de tokens** — O gráfico de 14 dias mostra os totais estimados de hoje, dos últimos 7 dias e dos últimos 30 dias. Passe o cursor sobre uma barra para ver os tokens novos e em cache de cada ferramenta naquele dia.

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/accounts-en-dark.png">
  <img src="docs/images/screenshots/accounts-en-light.png" width="400" alt="Horários locais de renovação e tempo restante para duas contas do Claude e uma do Codex no macOS.">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/windows-en-dark.png">
  <img src="docs/images/screenshots/windows-en-light.png" width="400" alt="Gráfico de 14 dias no Windows com o total de tokens, os tokens novos e os em cache por ferramenta no dia selecionado.">
</picture>
<br>
<sub>Renovação das cotas por conta · Consumo diário de tokens por ferramenta</sub>
</p>

## Instalação

- **macOS 14 ou posterior** (chip da Apple ou processador Intel) — Abra [QuotaKite.dmg](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite.dmg) e arraste o QuotaKite para a pasta Aplicativos.
- **Windows 10 ou 11** (64 bits) — Execute [QuotaKite-Setup.exe](https://github.com/rootSunc/QuotaKite/releases/latest/download/QuotaKite-Setup.exe). Não é preciso ter permissões de administrador nem instalar o .NET separadamente.

Abra o QuotaKite pela barra de menus ou pela área de notificação do Windows. Se alguma ferramenta não aparecer, selecione **••• → Add Tool or Account**.

<details>
<summary>Avisos ao abrir pela primeira vez</summary>

- **macOS** — O aplicativo ainda não passou pelo processo de notarização da Apple. Se o macOS bloquear a abertura, acesse **Ajustes do Sistema → Privacidade e Segurança → Abrir Mesmo Assim**.
- **Windows** — O instalador não tem assinatura digital. Se o SmartScreen exibir um aviso, selecione **Mais informações → Executar assim mesmo**.

</details>

<details>
<summary>Compilar a partir do código-fonte</summary>

| Plataforma | Compilação | Testes |
|---|---|---|
| [macOS](macos/Sources/QuotaKite/) (Xcode 16 ou posterior) | `make -C macos build` | `swift test --package-path macos` |
| [Windows](windows/src/) (SDK do .NET 10 ou posterior) | `dotnet build windows/src/QuotaKite` | `dotnet test windows/tests/QuotaKite.Tests` |

Os dois aplicativos incluem os mesmos [ícones dos provedores](shared/ProviderIcons/) e o mesmo [plugin do Claude Code](shared/claude-plugin/).

</details>

## Trocar de conta no terminal

Acesse **••• → Settings → Integrations** e instale a integração para Zsh ou Bash no macOS ou para PowerShell no Windows (clientes `.exe` nativos).

Se já instalou a integração, clique em **Update** e abra um novo terminal. Expanda a ferramenta no painel de cotas e clique em **Switch** ao lado da conta para novas sessões. As sessões abertas e os aplicativos de desktop permanecem inalterados. Para restaurar a conta, escolha **Settings → Accounts → Use CLI Default**.

A troca manual funciona com `claude`, `codex`, `cursor-agent` (também `agent` se apontar para o Cursor), `copilot` (contas do `gh`) e `agy`. Para o Cursor Agent, clique também em **Connect** em **Integrations** para que as versões da CLI que exigem hooks de usuário possam informar falhas.

Para o OpenCode, adicione várias chaves de API do mesmo serviço no QuotaKite e escolha a primeira com **Switch**. Execute `opencode -m provedor/modelo` com um modelo do seu plano. A CLI recebe as credenciais por variáveis de ambiente. Use apenas clientes, plugins e projetos de confiança.

OpenCode Go (`opencode-go`) · Kimi Code (`kimi-code-plan-cn`, `kimi-for-coding`) · GLM (`zai-coding-plan`, `zhipuai-coding-plan`)

### Trocar de conta durante uma sessão

Em **Settings → Switching**, selecione a conta padrão e pelo menos mais uma conta para cada ferramenta. Escolha apenas contas autorizadas a receber o mesmo código, a mesma conversa e os mesmos resultados das ferramentas.

Após selecionar as contas, inicie a ferramenta pela integração. Envie uma mensagem e clique em **Continue** ao lado da conta de destino no painel de cotas. **After turn** aguarda o fim do turno atual. Você pode cancelar enquanto espera. Se houver várias sessões, escolha pelo projeto e pelo ID do processo.

O QuotaKite reinicia a CLI no mesmo terminal. Claude Code e Codex usam uma cópia da conversa. Cursor Agent, Copilot e OpenCode retomam a sessão pelo ID. O Antigravity inicia uma nova conversa e solicita a leitura da anterior. Pode ser necessário autorizar o acesso. Entradas não enviadas e processos em segundo plano podem ser perdidos. A conta padrão continua a mesma.

### Continuar a sessão automaticamente com outra conta

Em **Settings → Switching**, selecione a conta padrão da ferramenta e pelo menos mais uma conta. Ative **Auto-switch at quota limit** para essa ferramenta e inicie-a em um novo terminal. OpenCode Go, Kimi Code e GLM têm opções independentes.

Em **Switch order**, a opção padrão **Most quota left** escolhe a conta disponível com o maior percentual de cota restante. Selecione **Custom order** e use as setas para definir a prioridade de cima para baixo. As novas sessões continuam começando com a conta padrão. O QuotaKite ignora contas já usadas nessa execução e contas com cota desconhecida ou esgotada.

Esse recurso experimental vem desativado por padrão. Ao atualizar, cada ferramenta mantém a configuração anterior. Desativar a troca automática preserva as contas selecionadas, a ordem e a retomada manual. Se não for possível confirmar o fim da cota ou não houver outra conta disponível, a sessão permanecerá aberta. Use o recurso apenas se o seu plano e a sua organização permitirem.

## Ferramentas compatíveis

| Ferramenta | Cotas | Várias contas | Consumo de tokens |
|---|---|:---:|:---:|
| <img src="shared/ProviderIcons/claude.png" width="20" align="absmiddle" alt="">&nbsp;**Claude** | 5 horas · Semanal | ✓ | Claude Code |
| <img src="shared/ProviderIcons/openai.png" width="20" align="absmiddle" alt="">&nbsp;**Codex** | 5 horas · Semanal | ✓ | ✓ |
| <img src="shared/ProviderIcons/cursor.png" width="20" align="absmiddle" alt="">&nbsp;**Grok / Cursor** | Semanal ou mensal | ✓ | ✓ |
| <img src="shared/ProviderIcons/antigravity.png" width="20" align="absmiddle" alt="">&nbsp;**Antigravity** | 5 horas · Semanal | ✓ | Gemini (desktop) |
| <img src="shared/ProviderIcons/copilot.png" width="20" align="absmiddle" alt="">&nbsp;**GitHub Copilot** | Mensal | ✓ | — |
| <img src="shared/ProviderIcons/windsurf.png" width="20" align="absmiddle" alt="">&nbsp;**Windsurf**<sup>†</sup> | Diária · Semanal · Mensal | — | — |
| <img src="shared/ProviderIcons/kiro.png" width="20" align="absmiddle" alt="">&nbsp;**Kiro**<sup>†</sup> | Mensal | — | — |
| <img src="shared/ProviderIcons/amp.png" width="20" align="absmiddle" alt="">&nbsp;**Amp**<sup>†</sup> | Diária · Mensal | — | — |
| <img src="shared/ProviderIcons/grok.png" width="20" align="absmiddle" alt="">&nbsp;**Grok CLI**<sup>†</sup> | Semanal · Mensal | — | — |
| <img src="shared/ProviderIcons/kimi.png" width="20" align="absmiddle" alt="">&nbsp;**Kimi Code**<sup>†</sup> | 5 horas · Semanal · Mensal | Chaves de API | ✓ |
| <img src="shared/ProviderIcons/workBuddy.png" width="20" align="absmiddle" alt="">&nbsp;**WorkBuddy**<sup>†</sup> | Apenas CodeBuddy CLI | China / Global | ✓ |
| <img src="shared/ProviderIcons/glm.png" width="20" align="absmiddle" alt="">&nbsp;**GLM Coding Plan**<sup>†</sup> | 5 horas · Semanal · Mensal | Chaves de API | — |
| <img src="shared/ProviderIcons/openCodeGo.png" width="20" align="absmiddle" alt="">&nbsp;**OpenCode Go**<sup>†</sup> | 5 horas · Semanal · Mensal | Chaves de API | — |

Mantenha o aplicativo de desktop do Antigravity aberto para contabilizar os tokens do Gemini. O QuotaKite consulta o serviço local do aplicativo para detectar mudanças. Algumas conversas antigas podem não aparecer. A contagem exclui o uso pela CLI.

As cotas variam conforme o plano. Nos planos mais recentes, o Grok e o Cursor compartilham uma cota semanal. Nos planos antigos do Cursor, a cota é renovada mensalmente.

† Testamos as ferramentas marcadas e a detecção de sessões no Windows apenas com dados de exemplo.

## Privacidade

O QuotaKite usa as sessões já iniciadas nas suas ferramentas. Você não precisa criar outra conta. O aplicativo não coleta dados de telemetria nem lê senhas ou cookies do navegador.

O QuotaKite armazena as chaves de API no app Acesso às Chaves do macOS ou no Gerenciador de Credenciais do Windows. As credenciais são enviadas somente ao respectivo provedor.

## Licença

[MIT](LICENSE) © rootSunc.
