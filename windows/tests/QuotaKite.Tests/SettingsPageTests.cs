namespace QuotaKite.Tests;

public sealed class SettingsPageTests : IDisposable
{
    private readonly Language saved = Text.Current;
    private static readonly Account Work = new(Provider.Claude, "work", "work@example.com", null, true);
    private static readonly Account Other = new(Provider.Claude, "other", "me@example.com", "/sample", false);
    private static readonly Account Codex = new(Provider.Codex, "work", "work@example.com", null, true);
    private static readonly Account Cursor = new(Provider.Cursor, "work", "work@example.com", null, true);
    private readonly SettingsPage page = new(new Settings(), [Work, Other, Codex, Cursor], false,
        [("Shell A", true), ("Shell B", false)], false);

    public void Dispose() => Text.Current = saved;

    [Fact]
    public void GeneralAndIntegrationState()
    {
        Text.Current = Language.En;
        var rows = page.Rows(SettingsTab.General).ToArray();
        Assert.Equal("English", rows[0].Value);
        Assert.Equal([false, true, true], rows.Skip(1).Select(r => r.Selected));
        Assert.Equal(["Connect", "Remove", "Install", "Connect"], page.Rows(SettingsTab.Integrations).Select(r => r.Value));
        page.Settings.CountsTokens = false;
        var model = page with { Connected = true, CursorConnected = true };
        Text.Current = Language.Zh;
        Assert.Equal("简体中文", model.Rows(SettingsTab.General).First().Value);
        Assert.Equal([false, false, true], model.Rows(SettingsTab.General).Skip(1).Select(r => r.Selected));
        Assert.Equal(["断开", "移除", "安装", "断开"], model.Rows(SettingsTab.Integrations).Select(r => r.Value));
        Assert.Equal("更新", (model with { OutdatedShells = new HashSet<string> { "Shell A" } }).Rows(SettingsTab.Integrations).ElementAt(1).Value);
        Assert.Equal(SettingsControl.Busy, (model with { PluginBusy = true }).Rows(SettingsTab.Integrations).First().Control);
    }

    [Fact]
    public void ManualChoiceUpdatesPanelDefaultsAndCanBeResetAfterSignOut()
    {
        Text.Current = Language.En;
        page.Settings.SelectTerminalAccount(Other);
        var rows = page.Rows(SettingsTab.Accounts).ToArray();
        Assert.Equal(SettingsAction.ResetTerminal, rows[1].Action);
        Assert.Equal(Provider.Claude, rows[1].Provider);
        Assert.Equal(Other.Label, rows[1].Detail);
        Assert.Equal("Panel only", rows[2].Value);
        Assert.Equal("Tray", rows[3].Value);
        Assert.Equal("Tray", rows[4].Value);
        Assert.Equal("Default", page.Rows(SettingsTab.Terminal).ElementAt(4).Detail);
        Assert.False(page.Rows(SettingsTab.Terminal).ElementAt(4).Selected);
        var signedOut = page with { Accounts = [Work, Codex, Cursor] };
        Text.Current = Language.Zh;
        Assert.Equal("所选账户不可用", signedOut.Rows(SettingsTab.Accounts).ElementAt(1).Detail);
        page.Settings.SelectTerminalAccount(Work);
        Assert.Equal(SettingsAction.Account, page.Rows(SettingsTab.Accounts).ElementAt(1).Action);
    }

    [Fact]
    public void AccountIdentityAndSwitchingHints()
    {
        Text.Current = Language.En;
        page.Settings.Hidden.Add(Other.Key);
        page.Settings.Names[Other.Key] = "Personal";
        Assert.Equal(new SettingsRow(SettingsAction.Account, "Claude", "Personal", SettingsControl.Menu, "Hidden", Account: Other),
            page.Rows(SettingsTab.Accounts).ElementAt(2));
        page.Settings.TerminalAccounts = [Other.Key, Codex.Key, "Claude:stale"];
        var rows = page.Rows(SettingsTab.Terminal).ToArray();
        Assert.Equal([Work, Other, Codex, Cursor], rows.Where(r => r.Action == SettingsAction.Share).Select(r => r.Account));
        Assert.Equal(TerminalAgent.Providers, rows.Where(r => r.Action == SettingsAction.AutoSwitch).Select(r => r.Provider!.Value));
        Assert.Equal("Shell A", rows[0].Value);
        Assert.Equal("Select the default account", rows[1].Detail);
        Assert.False(rows[2].Selected);
        Assert.DoesNotContain(rows, r => r.Action == SettingsAction.SwitchOrder);
        Assert.False(rows[3].Selected);
        Assert.True(rows[4].Selected);
        Assert.Equal("Add another account", rows[5].Detail);
        page.Settings.TerminalAccounts.Add(Work.Key);
        Assert.Equal("2 accounts selected", page.Rows(SettingsTab.Terminal).ElementAt(1).Detail);
        var empty = page with { Accounts = [] };
        Assert.Equal(SettingsAction.Add, Assert.Single(empty.Rows(SettingsTab.Accounts)).Action);
        Assert.Equal("Sign in to the default account", empty.Rows(SettingsTab.Terminal).ElementAt(1).Detail);
    }

    [Fact]
    public void SwitchOrderRowsAndReordering()
    {
        Text.Current = Language.En;
        var settings = page.Settings;
        settings.TerminalAccounts = [Work.Key, Other.Key];
        settings.UpdateSwitching(Provider.Claude, rule => rule.Enabled = true);
        SettingsRow Row(SettingsAction action, Provider tool) => page.Rows(SettingsTab.Terminal).Single(r => r.Action == action && r.Provider == tool);
        SettingsRow Share(Account account) => page.Rows(SettingsTab.Terminal).Single(r => r.Account == account);
        Assert.True(Row(SettingsAction.AutoSwitch, Provider.Claude).Selected);
        Assert.False(Row(SettingsAction.AutoSwitch, Provider.Codex).Selected);
        Assert.Equal("Most quota left", Row(SettingsAction.SwitchOrder, Provider.Claude).Value);
        Assert.Null(Share(Work).Rank);
        settings.SetCustomOrder(true, Provider.Claude, page.Accounts);
        Assert.Equal("Custom order", Row(SettingsAction.SwitchOrder, Provider.Claude).Value);
        Assert.Equal(1, Share(Work).Rank);
        Assert.False(Share(Other).CanMoveDown);
        settings.Move(Work, 1, page.Accounts);
        Assert.Equal(2, Share(Work).Rank);
        Assert.Equal(1, Share(Other).Rank);
        Assert.Equal("Default", Share(Work).Detail);
        settings.Move(Work, -1, page.Accounts);
        Assert.Equal(1, Share(Work).Rank);
    }
}
