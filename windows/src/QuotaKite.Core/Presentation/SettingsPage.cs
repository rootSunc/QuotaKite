namespace QuotaKite;

public enum SettingsTab { General, Accounts, Terminal, Integrations }

public enum SettingsAction
{
    Language, Login, Tokens, Updates, Add, Account, ResetTerminal,
    AutoSwitch, SwitchOrder, MoveUp, MoveDown, Integrations, AddAccount, Share, Plugin, Shell, CursorHooks,
}

public enum SettingsControl { Toggle, Check, Menu, Command, Busy }

public sealed record SettingsRow(SettingsAction Action, string Title, string Detail, SettingsControl Control,
    string Value = "", bool Selected = false, Account? Account = null, Provider? Provider = null, int? Rank = null, bool CanMoveDown = false)
{
    public bool Compact => Action is SettingsAction.Share or SettingsAction.AutoSwitch or SettingsAction.SwitchOrder;
}

/// Include sign-ins hidden from the quota panel so users can make them visible again.
public sealed record SettingsPage(Settings Settings, IReadOnlyList<Account> Accounts, bool Login,
    IReadOnlyList<(string Name, bool Installed)> Shells, bool Connected, bool PluginBusy = false, IReadOnlySet<string>? OutdatedShells = null,
    bool CursorConnected = false)
{
    public static string OrderTitle(bool custom) => custom ? L("Custom order", "自定义顺序") : L("Most quota left", "剩余额度优先");

    public static string Title(SettingsTab tab) => tab switch
    {
        SettingsTab.General => L("General", "通用"),
        SettingsTab.Accounts => L("Accounts", "账户"),
        SettingsTab.Terminal => L("Switching", "账户切换"),
        SettingsTab.Integrations => L("Integrations", "工具集成"),
        _ => throw new ArgumentOutOfRangeException(nameof(tab)),
    };

    public IEnumerable<SettingsRow> Rows(SettingsTab tab)
    {
        switch (tab)
        {
            case SettingsTab.General:
                yield return new(SettingsAction.Language, L("Language", "语言"), "", SettingsControl.Menu, Text.Name(Text.Current));
                yield return new(SettingsAction.Login, L("Launch at Login", "登录时启动"), "", SettingsControl.Toggle, Selected: Login);
                yield return new(SettingsAction.Tokens, L("Count Token Usage", "统计 Token 用量"),
                    L("Turning this off clears saved totals", "关闭后会清除已保存的用量统计"), SettingsControl.Toggle, Selected: Settings.CountsTokens);
                yield return new(SettingsAction.Updates, L("Check for Updates Automatically", "自动检查更新"),
                    L("Show new versions in the tray", "有新版本时在托盘提示"), SettingsControl.Toggle, Selected: Settings.ChecksForUpdates);
                break;
            case SettingsTab.Accounts:
                var count = Accounts.Count;
                var summary = count == 0 ? L("No accounts detected", "未检测到账户") :
                    L(count == 1 ? "1 account" : $"{count} accounts", $"{count} 个账户");
                yield return new(SettingsAction.Add, L("Add Tool or Account", "添加工具或账户"), "", SettingsControl.Menu, summary);
                foreach (var provider in TerminalAgent.Providers.Where(Settings.TerminalDefaults.ContainsKey))
                {
                    var active = Accounts.FirstOrDefault(a => a.Provider == provider && a.IsTerminalAccount && Settings.IsActive(a));
                    var detail = active == null ? L("Selected account unavailable", "所选账户不可用") : Name(active);
                    yield return new(SettingsAction.ResetTerminal, L($"{provider.Name()} · New sessions", $"{provider.Name()} · 新终端会话"),
                        detail, SettingsControl.Command, L("Use CLI Default", "恢复默认账户"), Provider: provider);
                }
                foreach (var account in Accounts)
                {
                    var visible = Settings.Tray.GetValueOrDefault(account.Key, Settings.Monitors(account));
                    var status = Settings.Hidden.Contains(account.Key) ? L("Hidden", "已隐藏") : visible ? L("Tray", "托盘") : L("Panel only", "仅面板");
                    yield return new(SettingsAction.Account, account.Provider.Name(), Name(account), SettingsControl.Menu, status, Account: account);
                }
                break;
            case SettingsTab.Terminal:
                var installed = Shells.Where(shell => shell.Installed).Select(shell => shell.Name).ToList();
                yield return new(SettingsAction.Integrations, L("Shell Integration", "终端集成"), L("Select accounts below, then start a session", "勾选下方账户后启动终端会话"), SettingsControl.Menu,
                    installed.Count switch { 0 => L("Set up", "去安装"), 1 => installed[0], _ => L("Both installed", "均已安装") });
                foreach (var provider in TerminalAgent.Providers)
                {
                    var group = Accounts.Where(account => account.Provider == provider && account.IsTerminalAccount).DistinctBy(a => a.Key).ToList();
                    var chosen = Settings.Approved(provider, group);
                    var rule = Settings.Switching(provider);
                    var hint = provider.UsesOpenCode() && !group.Any(Settings.IsActive)
                        ? group.Count == 0 ? L("Add API keys for OpenCode", "为 OpenCode 添加 API 密钥") : L("Click Switch in the quota panel", "请在额度面板点“切换”选择密钥")
                        : !group.Any(Settings.IsActive) ? L("Sign in to the default account", "请先登录默认账户")
                        : group.Count < 2 ? L("Add another account", "请再添加一个账户")
                        : chosen.Length == 0 ? L("Select the default and one more", "请选择默认账户和至少一个其他账户")
                        : !chosen.Any(Settings.IsActive) ? L("Select the default account", "请选择默认账户")
                        : !chosen.Any(chosen.First(Settings.IsActive).CanContinue) ? L("Select another account", "请再选择一个账户")
                        : provider.UsesOpenCode() ? L("Use opencode -m provider/model", "运行 opencode -m 服务/模型")
                        : provider == Provider.Cursor && !CursorConnected ? L("Connect Cursor Agent in Integrations", "请在工具集成中连接 Cursor Agent")
                        : L($"{chosen.Length} accounts selected", $"已选 {chosen.Length} 个账户");
                    var title = provider.UsesOpenCode() && provider != Provider.OpenCodeGo ? "OpenCode · " + provider.Name() : provider.Name();
                    yield return new(SettingsAction.AddAccount, title, hint, SettingsControl.Command, L("Add", "添加"), Provider: provider);
                    yield return new(SettingsAction.AutoSwitch, L("Auto-switch at quota limit", "额度用尽时自动切换"), "",
                        SettingsControl.Toggle, Selected: rule.Enabled, Provider: provider);
                    if (chosen.Length >= 2)
                        yield return new(SettingsAction.SwitchOrder, L("Switch order", "切换顺序"), "", SettingsControl.Menu, OrderTitle(rule.Custom), Provider: provider);
                    var ranked = rule.Custom && chosen.Length >= 2;
                    var displayed = ranked ? chosen.Concat(group.Where(a => !Settings.TerminalAccounts.Contains(a.Key))) : group;
                    foreach (var (index, account) in displayed.Index())
                        yield return new(SettingsAction.Share, Name(account), Settings.IsActive(account) ? L("Default", "默认") : "",
                            SettingsControl.Check, Selected: Settings.TerminalAccounts.Contains(account.Key), Account: account,
                            Rank: ranked && index < chosen.Length ? index + 1 : null, CanMoveDown: ranked && index + 1 < chosen.Length);
                }
                break;
            case SettingsTab.Integrations:
                yield return new(SettingsAction.Plugin, L("Claude Code Live Data", "Claude Code 实时数据"),
                    L("Update quotas after each message", "每条消息后更新 Claude 额度"), PluginBusy ? SettingsControl.Busy : SettingsControl.Command,
                    PluginBusy ? L("Working…", "处理中…") : Connected ? L("Disconnect", "断开") : L("Connect", "连接"));
                foreach (var shell in Shells)
                    yield return new(SettingsAction.Shell, shell.Name, L("Switch accounts in the terminal", "在终端中切换账户"),
                        SettingsControl.Command, OutdatedShells?.Contains(shell.Name) == true ? L("Update", "更新") : shell.Installed ? L("Remove", "移除") : L("Install", "安装"));
                yield return new(SettingsAction.CursorHooks, "Cursor Agent", L("Detect prompts and quota failures", "识别会话和额度耗尽事件"),
                    SettingsControl.Command, CursorConnected ? L("Disconnect", "断开") : L("Connect", "连接"));
                break;
        }
    }

    private string Name(Account account)
    {
        var name = Settings.Names.GetValueOrDefault(account.Key, account.Label);
        return name.Length == 0 ? L("Default account", "默认账户") : name;
    }
}
