using System.Diagnostics;
using Microsoft.Win32;

namespace QuotaKite;

internal sealed class TrayApp : ApplicationContext
{
    private readonly Control invoker = new();
    private readonly Scheduler scheduler;
    private readonly TokenCounter tokens;
    private readonly NotifyIcon icon = new();
    private readonly System.Windows.Forms.Timer updateTimer = new();
    private PanelForm? panel;
    private SettingsForm? settingsForm;
    private bool pluginBusy;
    private DateTime panelClosed;
    private TrayStatus? shown;
    private UpdateChecker.Release? update;
    private bool isUpdating;
    private Settings Settings => scheduler.Settings;

    public TrayApp(bool openPanel, bool openTokens)
    {
        invoker.CreateControl();
        _ = invoker.Handle;
        scheduler = new(Post);
        scheduler.Changed += () => { UpdateIcon(); UpdatePanel(); };
        scheduler.AccountsChanged += () =>
        {
            if (settingsForm?.CurrentTab is SettingsTab.Accounts or SettingsTab.Terminal) RefreshSettings();
        };
        scheduler.Activity += UpdatePanel;
        icon.MouseUp += IconClicked;
        UpdateIcon();
        icon.Visible = true;
        SystemEvents.UserPreferenceChanged += PreferenceChanged;
        SystemEvents.PowerModeChanged += PowerChanged;
        scheduler.Start();
        Task.Run(ClaudePlugin.UpdateIfNeeded);
        tokens = new(Post);
        tokens.Changed += UpdatePanel;
        if (Settings.CountsTokens) tokens.Start();

        // Enable launch at login only on the first run after installation.
        if (!Settings.LoginItemSet && LoginItem.IsInstalled) { LoginItem.Enabled = true; Settings.LoginItemSet = true; Settings.Save(); }
        UpdateInstaller.CleanUp();
        updateTimer.Tick += (_, _) => CheckForUpdate();
        CheckForUpdate();
        if (openPanel || openTokens) Task.Delay(1500).ContinueWith(_ => Post(openTokens ? OpenTokens : OpenPanel), TaskScheduler.Default);
    }

    private void Post(Action action)
    {
        try { invoker.BeginInvoke(action); }
        catch (InvalidOperationException) { }   // The app is quitting.
    }

    private void PreferenceChanged(object sender, UserPreferenceChangedEventArgs e) { if (e.Category == UserPreferenceCategory.General) Post(() => { shown = null; UpdateIcon(); panel?.Invalidate(); settingsForm?.Invalidate(); }); }
    private void PowerChanged(object sender, PowerModeChangedEventArgs e) { if (e.Mode == PowerModes.Resume) Task.Delay(5000).ContinueWith(_ => Post(() => scheduler.Refresh(Trigger.Timer)), TaskScheduler.Default); }   // Allow the network to recover.

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            SystemEvents.UserPreferenceChanged -= PreferenceChanged;
            SystemEvents.PowerModeChanged -= PowerChanged;
            panel?.Close();
            settingsForm?.Close();
            icon.Visible = false;
            icon.Dispose();
            updateTimer.Dispose();
            scheduler.Dispose();
            tokens.Dispose();
            invoker.Dispose();
        }
        base.Dispose(disposing);
    }

    // Tray icon

    private void UpdateIcon()
    {
        var status = TrayStatus.From(scheduler.Rows, update?.Version, DateTimeOffset.UtcNow);
        if (status.Equals(shown)) return;
        shown = status;
        var old = icon.Icon;
        icon.Icon = TrayIcon.Create(status);
        icon.Text = status.Tooltip;
        old?.Dispose();
    }

    private void IconClicked(object? sender, MouseEventArgs e)
    {
        if (e.Button == MouseButtons.Right)
        {
            Native.SetForegroundWindow(invoker.Handle);   // Dismiss the menu when clicking elsewhere.
            Menu().Show(Cursor.Position);
        }
        // Clicking the icon while the panel is open first closes it by taking focus.
        else if (e.Button == MouseButtons.Left && panel == null && DateTime.UtcNow - panelClosed > TimeSpan.FromMilliseconds(300)) OpenPanel();
    }

    private void CheckForUpdate()
    {
        updateTimer.Stop();
        update = UpdateChecker.Available(Settings, Program.Version);
        UpdateIcon();
        if (!Settings.ChecksForUpdates) return;
        var now = DateTimeOffset.UtcNow;
        var delay = UpdateChecker.Delay(Settings.LastUpdateCheck, now);
        updateTimer.Interval = (int)Math.Ceiling((delay > TimeSpan.Zero ? delay : UpdateChecker.Interval).TotalMilliseconds);
        updateTimer.Start();
        if (delay > TimeSpan.Zero) return;
        // Count attempts, including failed requests, so relaunching cannot trigger a retry.
        Settings.LastUpdateCheck = now;
        Settings.Save();
        Task.Run(UpdateChecker.Check).ContinueWith(task => Post(() =>
        {
            if (!task.IsCompletedSuccessfully || task.Result is not { } release) return;
            Settings.LatestRelease = release;
            Settings.Save();
            update = UpdateChecker.Available(Settings, Program.Version);
            UpdateIcon();
        }), TaskScheduler.Default);
    }

    private async void InstallUpdate(UpdateChecker.Release release)
    {
        if (isUpdating || update != release) return;
        if (!Dialogs.Confirm(L($"Update to QuotaKite {release.Version}?", $"更新到 QuotaKite {release.Version}？"),
            L("QuotaKite will download the installer from GitHub and open it. Installation will close QuotaKite.", "QuotaKite 将从 GitHub 下载并打开安装程序。安装时会关闭 QuotaKite。"),
            L("Download and Install", "下载并安装"))) return;
        isUpdating = true;
        try
        {
            await UpdateInstaller.Run(release);
        }
        catch (Exception e) when (e is IOException or InvalidDataException or UnauthorizedAccessException or HttpRequestException
            or OperationCanceledException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            var message = e is InvalidDataException
                ? L("The update failed verification. Nothing was installed.", "更新包校验失败，未安装更新。")
                : L("Try again or download the update from GitHub.", "请重试，或前往 GitHub 手动下载更新。");
            if (Dialogs.Confirm(L("Couldn't Update QuotaKite", "无法更新 QuotaKite"), message, L("Open Release Page", "打开发布页")))
                OpenWebsite(release.Page);
        }
        finally { isUpdating = false; }
    }

    // Panel

    private void OpenPanel()
    {
        if (panel != null) return;
        panel = new PanelForm(Cursor.Position, () => scheduler.Refresh(Trigger.Manual), tokens.Refresh, (control, point) => ShowMenu(Menu(), control, point), (control, point) =>
        {
            var menu = NewMenu();
            FillAddMenu(menu.Items);
            ShowMenu(menu, control, point);
        }, SwitchAccount, ContinueSession);
        panel.FormClosed += (_, _) => { panel = null; panelClosed = DateTime.UtcNow; };
        UpdatePanel();
        panel.Show();
        UpdatePanel();   // The screen scale is known after the first show.
        panel.Activate();
        Native.SetForegroundWindow(panel.Handle);
        scheduler.Refresh(Trigger.Open);
    }

    private void ContinueSession(List<LiveSession.Option> options, Control control, Point point)
    {
        void Perform(LiveSession.Option option)
        {
            if (!new LiveSession.Directory().Perform(option))
                Dialogs.Tell(L("Session Unavailable", "会话不可用"),
                    L("The turn may have changed. Reopen the quota panel and try again.", "当前轮次可能已改变，请重新打开额度面板再试。"));
            panel?.RefreshSessions();
        }
        if (options.Count == 1) { Perform(options[0]); return; }
        var menu = NewMenu();
        foreach (var option in options)
        {
            var source = scheduler.AllAccounts.FirstOrDefault(a => a.Key == option.Session.Source);
            var name = source == null ? "" : scheduler.Name(source);
            Add(menu.Items, name + " · " + option.Label, () => Perform(option));
        }
        ShowMenu(menu, control, point);
    }

    private void OpenTokens() { OpenPanel(); panel?.Switch(toTokens: true); }

    /// Keep the tray popup open while a menu has focus.
    private void ShowMenu(ContextMenuStrip menu, Control control, Point point)
    {
        if (panel is { } open)
        {
            open.KeepOpen = true;
            menu.Closed += (_, _) => { open.KeepOpen = false; if (!open.IsDisposed && Form.ActiveForm != open) open.Activate(); };
        }
        menu.Show(control, point);
    }

    private void UpdatePanel() => panel?.Show(scheduler, tokens);

    // Menu

    private ContextMenuStrip NewMenu()
    {
        var menu = new ContextMenuStrip();
        menu.Closed += (_, _) => Post(menu.Dispose);
        return menu;
    }

    private ContextMenuStrip Menu()
    {
        var menu = NewMenu();
        var items = menu.Items;
        if (isUpdating)
        {
            items.Add(new ToolStripMenuItem(L("Updating QuotaKite…", "正在更新 QuotaKite…")) { Enabled = false });
            items.Add(new ToolStripSeparator());
        }
        else if (update is { } release)
        {
            if (release.Digest != null)
                Add(items, L($"Update to QuotaKite {release.Version}…", $"更新到 QuotaKite {release.Version}…"), () => InstallUpdate(release));
            else
                Add(items, L($"View QuotaKite {release.Version} on GitHub…", $"在 GitHub 上查看 QuotaKite {release.Version}…"), () => OpenWebsite(release.Page));
            items.Add(new ToolStripSeparator());
        }
        Add(items, L("Refresh Now", "立即刷新"), () => scheduler.Refresh(Trigger.Manual));
        if (tokens.IsEnabled) Add(items, L("Token Usage", "Token 用量"), OpenTokens);
        items.Add(new ToolStripSeparator());

        FillAddMenu(Submenu(items, L("Add Tool or Account", "添加工具或账户")).DropDownItems);
        items.Add(new ToolStripSeparator());

        Add(items, L("Settings…", "设置…"), OpenSettings);
        Add(items, L("Quit QuotaKite", "退出 QuotaKite"), ExitThread);
        return menu;
    }

    // Settings

    private static readonly Dictionary<string, string> Profiles = new()
    {
        ["PowerShell 7"] = "PowerShell",
        ["Windows PowerShell"] = "WindowsPowerShell",
    };

    private static string Profile(string name) => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
        Profiles[name], "Microsoft.PowerShell_profile.ps1");

    private void OpenSettings()
    {
        panel?.Close();
        if (settingsForm == null)
        {
            settingsForm = new SettingsForm(tab => RefreshSettings(tab), PerformSetting);
            settingsForm.FormClosed += (_, _) => settingsForm = null;
            settingsForm.Activated += (_, _) => RefreshSettings();
            RefreshSettings();
            settingsForm.Show();
        }
        settingsForm.Activate();
        Native.SetForegroundWindow(settingsForm.Handle);
    }

    private void RefreshSettings(SettingsTab? target = null)
    {
        if (settingsForm == null) return;
        var tab = target ?? settingsForm.CurrentTab;
        var shells = tab is SettingsTab.Terminal or SettingsTab.Integrations
            ? Profiles.Keys.Select(name => (name, new ShellIntegration(Profile(name)).Installed)).ToArray() : [];
        var outdated = Profiles.Keys.Where(name => tab == SettingsTab.Integrations && new ShellIntegration(Profile(name)).NeedsUpdate).ToHashSet();
        var page = new SettingsPage(Settings, scheduler.AllAccounts.ToList(), tab == SettingsTab.General && LoginItem.Enabled,
            shells, tab == SettingsTab.Integrations && ClaudePlugin.IsInstalled, pluginBusy, outdated,
            (tab is SettingsTab.Terminal or SettingsTab.Integrations) && CursorHooks.Current.Installed);
        settingsForm.Display(tab, page.Rows(tab).ToArray());
    }

    private void PerformSetting(SettingsRow row, Point point)
    {
        if (settingsForm == null) return;
        switch (row.Action)
        {
            case SettingsAction.Language or SettingsAction.Add or SettingsAction.Account:
                var menu = NewMenu();
                if (row.Action == SettingsAction.Language)
                {
                    foreach (var language in Enum.GetValues<Language>())
                        Add(menu.Items, Text.Name(language), () => SetLanguage(language), language == Text.Current);
                }
                else if (row.Action == SettingsAction.Add) FillAddMenu(menu.Items);
                else AccountMenu(menu.Items, row.Account!);
                menu.Show(settingsForm, point);
                return;
            case SettingsAction.Login:
                try { LoginItem.Enabled = !LoginItem.Enabled; }
                catch (Exception e) when (e is UnauthorizedAccessException or IOException or System.Security.SecurityException)
                { Dialogs.Tell(L("Couldn't Change Login Item", "无法更改登录项"), e.Message); }
                break;
            case SettingsAction.Tokens:
                Settings.CountsTokens = !Settings.CountsTokens;
                Settings.Save();
                if (Settings.CountsTokens) tokens.Start(); else tokens.Stop();
                UpdatePanel();
                break;
            case SettingsAction.Updates:
                Settings.ChecksForUpdates = !Settings.ChecksForUpdates;
                Settings.Save();
                CheckForUpdate();
                break;
            case SettingsAction.ResetTerminal:
                Settings.TerminalDefaults.Remove(row.Provider!.Value);
                scheduler.SaveSettings();
                break;
            case SettingsAction.AutoSwitch:
                Settings.UpdateSwitching(row.Provider!.Value, rule => rule.Enabled = !rule.Enabled);
                Settings.Save();
                break;
            case SettingsAction.SwitchOrder:
                var tool = row.Provider!.Value;
                var order = NewMenu();
                foreach (var custom in new[] { false, true })
                    Add(order.Items, SettingsPage.OrderTitle(custom), () =>
                    {
                        Settings.SetCustomOrder(custom, tool, scheduler.AllAccounts);
                        Settings.Save();
                    }, Settings.Switching(tool).Custom == custom);
                order.Show(settingsForm, point);
                return;
            case SettingsAction.MoveUp or SettingsAction.MoveDown:
                Settings.Move(row.Account!, row.Action == SettingsAction.MoveUp ? -1 : 1, scheduler.AllAccounts);
                Settings.Save();
                break;
            case SettingsAction.Integrations: RefreshSettings(SettingsTab.Integrations); return;
            case SettingsAction.AddAccount:
                var provider = row.Provider!.Value;
                if (!provider.UsesOpenCode()) { AddAccount(provider); break; }
                var keys = NewMenu();
                foreach (var (name, host) in provider.KeyHosts()) Add(keys.Items, name + "…", () => AddKey(provider, name, host));
                keys.Show(settingsForm, point);
                return;
            case SettingsAction.Share: ToggleSharing(row.Account!); break;
            case SettingsAction.Shell: ToggleShell(row.Title); break;
            case SettingsAction.CursorHooks:
                var hooks = CursorHooks.Current;
                var connected = hooks.Installed;
                var detail = connected
                    ? L("Remove QuotaKite commands from ~/.cursor/hooks.json.", "从 ~/.cursor/hooks.json 移除 QuotaKite 命令。")
                    : L("Add commands to ~/.cursor/hooks.json for session switching. QuotaKite only tracks Cursor sessions started through the shell integration.",
                        "在 ~/.cursor/hooks.json 添加会话切换命令。QuotaKite 只跟踪通过终端集成启动的 Cursor 会话。");
                if (!Dialogs.Confirm("Cursor Agent", detail, connected ? L("Disconnect", "断开") : L("Connect", "连接"))) return;
                try { hooks.SetInstalled(!connected); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidDataException or ArgumentException)
                { Dialogs.Tell(L("Couldn't Edit Cursor Hooks", "无法编辑 Cursor 钩子"), e.Message); }
                break;
            case SettingsAction.Plugin: if (!pluginBusy) TogglePlugin(ClaudePlugin.IsInstalled); break;
        }
        RefreshSettings();
    }

    private static bool HasShellIntegration(Provider provider = Provider.Claude) => Profiles.Keys.Any(name =>
    {
        var integration = new ShellIntegration(Profile(name));
        return integration.Installed && (provider is Provider.Claude or Provider.Codex || !integration.NeedsUpdate);
    });

    private void SwitchAccount(Account account)
    {
        if (!account.IsTerminalAccount || Settings.IsActive(account) ||
            !scheduler.AllAccounts.Any(a => a.Key == account.Key && a.Home == account.Home && !a.IsDesktop)) return;
        if ((!account.Provider.UsesHome() || account.Home != null) && !HasShellIntegration(account.Provider))
        {
            panel?.Close();
            if (Dialogs.Confirm(L("Set Up Terminal Switching", "设置终端账户切换"),
                L("Install or update the integration for your shell and open a new terminal. Then choose the account again.",
                  "请先为使用的 Shell 安装或更新集成，新开终端后再选择账户。"), L("Open Integrations", "打开工具集成")))
            {
                OpenSettings();
                RefreshSettings(SettingsTab.Integrations);
            }
            return;
        }
        Settings.SelectTerminalAccount(account);
        scheduler.SaveSettings();
        RefreshSettings();
    }

    private void ToggleShell(string name)
    {
        var profile = Profile(name);
        var integration = new ShellIntegration(profile);
        var update = integration.NeedsUpdate;
        var active = integration.Installed && !update;
        var detail = active
            ? L($"Remove the QuotaKite block from {profile}. Removing the last integration resets terminal account choices. Open a new terminal afterward.", $"从 {profile} 移除 QuotaKite 配置，重新打开终端后生效。移除最后一个集成会恢复终端默认账户。")
            : L($"Set up {string.Join(", ", TerminalAgent.Commands)} in {profile}. Open a new terminal afterward. Auto-Switch is optional.",
                $"在 {profile} 中配置 {string.Join("、", TerminalAgent.Commands)}。完成后新开终端，无需开启自动切换。");
        if (!Dialogs.Confirm(name, detail, update ? L("Update", "更新") : active ? L("Remove", "移除") : L("Install", "安装"))) return;
        try
        {
            integration.SetInstalled(!active, Path.Combine(AppContext.BaseDirectory, "QuotaKite.Terminal.exe"));
            if (active && !HasShellIntegration())
            {
                Settings.TerminalDefaults.Clear();
                scheduler.SaveSettings();
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidDataException or ArgumentException)
        { Dialogs.Tell(L("Couldn't Edit Shell Profile", "无法编辑 Shell 配置"), e.Message); }
    }

    private void ToggleSharing(Account account)
    {
        var provider = account.Provider;
        if (Settings.TerminalAccounts.Remove(account.Key))
        {
            new LiveSession.Directory().CancelRequests(account.Key);
        }
        else
        {
            var tool = provider.UsesOpenCode() ? "OpenCode" : provider.Name();
            if (!Dialogs.Confirm(L($"Allow session sharing with {scheduler.Name(account)}?", $"允许与 {scheduler.Name(account)} 共享会话？"),
                L($"When you continue a session, {tool} restarts in the same terminal and shares the conversation, code and tool output with the selected account. Unsaved input and running processes may be lost. Only allow accounts authorized for the same data.",
                  $"手动或自动接续会话时，{tool} 会在原终端重启，并与所选账户共享对话、代码和工具输出。未发送的输入和运行中的进程可能丢失。请只选择获准访问相同数据的账户。"), L("Allow", "允许"))) return;
            Settings.AllowSharing(account);
        }
        scheduler.SaveSettings();
    }

    /// List detected tools first, then tools that can be added manually.
    private void FillAddMenu(ToolStripItemCollection items)
    {
        void Entries(Provider provider)
        {
            var hosts = provider.KeyHosts();
            if (hosts.Length == 0) Add(items, provider.Name() + "…", () => AddAccount(provider));
            foreach (var (name, host) in hosts) Add(items, name + "…", () => AddKey(provider, name, host));
        }
        var detected = scheduler.AllAccounts.Select(account => account.Provider).ToHashSet();
        foreach (var provider in ProviderInfo.All.Where(provider => detected.Contains(provider) && (provider.CanAddAccounts() || provider.KeyHosts().Length > 0))) Entries(provider);
        var missing = ProviderInfo.All.Where(provider => !detected.Contains(provider)).ToList();
        if (missing.Count == 0) return;
        if (items.Count > 0) items.Add(new ToolStripSeparator());
        items.Add(new ToolStripMenuItem(L("Not Detected on This PC", "本机未检测到")) { Enabled = false });
        missing.ForEach(Entries);
    }

    private static void OpenWebsite(string url) => Process.Start(new ProcessStartInfo(url) { UseShellExecute = true })?.Dispose();

    private static ToolStripMenuItem Submenu(ToolStripItemCollection items, string title) { var item = new ToolStripMenuItem(title); items.Add(item); return item; }
    private void Add(ToolStripItemCollection items, string title, Action action, bool isChecked = false)
    {
        var item = new ToolStripMenuItem(title) { Checked = isChecked };
        // Wait for the menu to close so dialogs can take focus.
        item.Click += (_, _) => Post(() => { action(); RefreshSettings(); });
        items.Add(item);
    }

    private void SetLanguage(Language language)
    {
        QuotaKite.Text.Current = Settings.Language = language;
        Settings.Save();
        shown = null;
        UpdateIcon();
        UpdatePanel();
        scheduler.Refresh(Trigger.Timer);   // Discovery supplies the localized default account names.
    }

    private void AccountMenu(ToolStripItemCollection items, Account account)
    {
        var key = account.Key;
        bool inTray = scheduler.IsInTray(account), hidden = Settings.Hidden.Contains(key);
        if (account.IsTerminalAccount)
        {
            Add(items, L("Use for New Terminal Sessions", "用于新的终端会话"), () => SwitchAccount(account), Settings.IsActive(account));
            items.Add(new ToolStripSeparator());
        }
        Add(items, L("Show in Tray Icon", "参与托盘图标显示"), () => { Settings.Tray[key] = !inTray; scheduler.SaveSettings(); }, inTray);
        Add(items, L("Show in Panel", "在面板中显示"), () =>
        {
            if (hidden) Settings.Hidden.Remove(key); else Settings.Hidden.Add(key);
            scheduler.SaveSettings();
            if (hidden) scheduler.Refresh(Trigger.Timer);
        }, !hidden);
        Add(items, L("Rename…", "改名…"), () =>
        {
            if (Dialogs.Ask(L("Account Name", "账户名称"), L("Leave empty to restore the default name.", "留空则恢复默认名称。"), scheduler.Name(account)) is not { } name) return;
            if (name == "") Settings.Names.Remove(key); else Settings.Names[key] = name;
            scheduler.SaveSettings();
        });
        var saved = account is { Provider: Provider.Cursor, IsCurrent: false };
        if (account.Home == null && !saved && !KeyStore.Owns(account)) return;
        items.Add(new ToolStripSeparator());
        Add(items, L("Remove…", "移除…"), () =>
        {
            if (!Dialogs.Confirm(L("Remove this account?", "移除这个账户？"), L("This only deletes the sign-in saved by QuotaKite. Sign-ins elsewhere aren't affected.", "只会删除 QuotaKite 保存的这份登录，不影响其他位置的登录。"), L("Remove", "移除"))) return;
            Settings.Cursor.RemoveAll(login => saved && login.Id == account.Id);
            Settings.ForgetTerminalAccount(account);
            Settings.Keys.RemoveAll(entry => entry.Provider == account.Provider && entry.Id == account.Id);
            scheduler.SaveSettings();
            Task.Run(() => AccountSetup.Remove(account)).ContinueWith(_ => Post(() => scheduler.Refresh(Trigger.Timer)), TaskScheduler.Default);
        });
    }

    // Account setup and Claude plugin

    /// 填写 API 密钥。先向官方接口查一次，被拒绝就不保存
    private void AddKey(Provider provider, string name, string? host)
    {
        var title = L($"Add {name}", $"添加 {name}");
        if (Dialogs.Ask(title, L("If you sign in with the official tool, QuotaKite finds it automatically. Otherwise, paste an API key from your plan. It's stored in Windows Credential Manager and sent only to the official service.", "用官方工具登录后，QuotaKite 会自动识别。也可以在这里粘贴套餐的 API 密钥：只保存在 Windows 凭据管理器，只发给官方服务。"), "", secret: true) is not { } key) return;
        if (!KeyStore.IsValid(key)) { Dialogs.Tell(L("Invalid key", "密钥无效"), L("Check that you copied the whole key.", "请检查是否复制完整。")); return; }
        var account = new Account(provider, KeyStore.Id(key, host), name, null, true);
        Task.Run(() => ManualSetup.AddKey(key, account)).ContinueWith(task => Post(() =>
        {
            if ((task.IsCompletedSuccessfully ? task.Result : Failure.QueryFailed.Text) is { } problem) { Dialogs.Tell(L($"Couldn't add {name}", $"无法添加 {name}"), problem); return; }
            Settings.Keys.RemoveAll(entry => entry.Provider == provider && entry.Id == account.Id);
            Settings.Keys.Add(new(provider, account.Id, name));
            scheduler.SaveSettings();
            scheduler.Refresh(Trigger.Timer);
        }), TaskScheduler.Default);
    }

    private void AddAccount(Provider provider)
    {
        if (!provider.CanAddAccounts())
        {
            if (Dialogs.Confirm(L($"{provider.Name()} wasn't detected", $"没有检测到 {provider.Name()}"), L($"Install the official {provider.Name()} app or command-line tool and sign in. QuotaKite finds it automatically within 5 minutes, or when you refresh.", $"请安装官方的 {provider.Name()} 应用或命令行工具并登录。QuotaKite 会在 5 分钟内自动识别，点刷新可以立即检测。"), L("Open Website", "打开官网"))) OpenWebsite(provider.Website());
            return;
        }
        if (!Dialogs.Confirm(L($"Add {provider.Name()} account", $"添加 {provider.Name()} 账户"), AccountSetup.Explanation(provider), L("Sign in", "登录"))) return;
        if (provider == Provider.Cursor && CursorSource.HasCliLogin)
        {
            if (CursorSource.SaveCurrent() is not { } saved) { Dialogs.Tell(L("Couldn't save the current Cursor sign-in", "无法保存当前的 Cursor 登录"), L("Nothing was changed.", "未做任何更改。")); return; }
            Settings.Cursor.RemoveAll(login => login.Id == saved.Id);
            Settings.Cursor.Add(saved);
            scheduler.SaveSettings();
        }
        Task.Run(() => AccountSetup.Login(provider, () => Post(() => scheduler.Refresh(Trigger.Timer)))).ContinueWith(task => Post(() =>
        {
            if (task.Result is { } problem) Dialogs.Tell(L("Couldn't start sign-in", "无法开始登录"), problem);
        }), TaskScheduler.Default);
    }

    private void TogglePlugin(bool connected)
    {
        var message = connected
            ? L("This uninstalls the quotakite plugin from Claude Code. Claude quotas will then update only occasionally.", "将从 Claude Code 卸载 quotakite 插件。之后 Claude 额度只能不定时更新。")
            : L("This installs the quotakite plugin in Claude Code. It only writes your 5-hour and weekly usage percentages and reset times to this PC, plus your account email in desktop app sessions. It doesn't read conversations or change your status line. Takes effect in new sessions.", "将在 Claude Code 中安装 quotakite 插件。它只把 5 小时和每周的已用百分比、重置时间写到本机，桌面版会话还会写入账户邮箱；不读取对话，也不改状态栏设置。新开的会话生效。");
        if (!Dialogs.Confirm(connected ? L("Disconnect Claude Code?", "断开 Claude Code？") : L("Connect Claude Code?", "连接 Claude Code？"), message, connected ? L("Disconnect", "断开") : L("Connect", "连接"))) return;
        pluginBusy = true;
        Task.Run(() => connected ? ClaudePlugin.Uninstall() : ClaudePlugin.Install()).ContinueWith(task => Post(() =>
        {
            pluginBusy = false;
            RefreshSettings();
            if (task.Result is { } problem) Dialogs.Tell(L("Couldn't finish", "操作没有完成"), problem);
        }), TaskScheduler.Default);
    }
}
