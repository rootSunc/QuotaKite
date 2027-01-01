using System.Text.Json;

namespace QuotaKite;

public sealed record SavedLogin(string Id, string Label);
/// 手动填写的 API 密钥。密钥本身在凭据管理器里
public sealed record SavedKey(Provider Provider, string Id, string Label);
public sealed record SeenLogin(string Id, DateTimeOffset Since);

public sealed class Settings
{
    public Dictionary<string, string> Names { get; set; } = [];
    public HashSet<string> Hidden { get; set; } = [];
    /// 用户对“是否参与托盘显示”的选择；没有选过的按是否为当前账户决定
    public Dictionary<string, bool> Tray { get; set; } = [];
    public List<SavedLogin> Cursor { get; set; } = [];
    /// 某个目录里的账户是从什么时候开始使用的，用来排除切换账户之前的日志
    public Dictionary<string, SeenLogin> Seen { get; set; } = [];
    /// 已经默认开启过登录时启动。之后以用户的选择为准
    public bool LoginItemSet { get; set; }
    public Language Language { get; set; } = Language.En;
    public List<SavedKey> Keys { get; set; } = [];
    /// Old versions used one switch. Keep its value until the first per-tool edit.
    public bool TerminalAutoSwitch { get; set; }
    public Dictionary<Provider, SwitchingRule> TerminalRules { get; set; } = [];
    /// Only explicitly selected accounts can send or receive session history.
    public HashSet<string> TerminalAccounts { get; set; } = [];
    /// Start new interactive sessions with this account. Never persist its credentials or path.
    public Dictionary<Provider, string> TerminalDefaults { get; set; } = [];

    public SwitchingRule Switching(Provider provider) => TerminalRules.GetValueOrDefault(provider) ?? new() { Enabled = TerminalAutoSwitch };

    public void UpdateSwitching(Provider provider, Action<SwitchingRule> edit)
    {
        if (!TerminalAgent.Providers.Contains(provider)) return;
        if (TerminalAutoSwitch)
            foreach (var tool in TerminalAgent.Providers) TerminalRules.TryAdd(tool, new() { Enabled = true });
        TerminalAutoSwitch = false;
        var rule = Switching(provider);
        edit(rule);
        TerminalRules[provider] = rule;
    }

    public Account[] Approved(Provider provider, IEnumerable<Account> accounts) =>
        Switching(provider).Ordered(accounts.Where(a => a.Provider == provider && a.IsTerminalAccount && TerminalAccounts.Contains(a.Key))
            .DistinctBy(a => a.Key)).ToArray();

    public void AllowSharing(Account account)
    {
        if (!account.IsTerminalAccount) return;
        TerminalAccounts.Add(account.Key);
        var rule = Switching(account.Provider);
        if (rule.Custom || rule.Order.Count > 0) rule.AppendMissing([account.Key]);
    }

    public void SetCustomOrder(bool custom, Provider provider, IEnumerable<Account> accounts)
    {
        var keys = Approved(provider, accounts).Select(a => a.Key);
        UpdateSwitching(provider, rule =>
        {
            rule.Custom = custom;
            if (custom) rule.AppendMissing(keys);
        });
    }

    public void Move(Account account, int offset, IEnumerable<Account> accounts)
    {
        var provider = account.Provider;
        var keys = Approved(provider, accounts).Select(a => a.Key).ToList();
        int i = keys.IndexOf(account.Key);
        if (!Switching(provider).Custom || offset is not (1 or -1) || i < 0 || i + offset < 0 || i + offset >= keys.Count) return;
        UpdateSwitching(provider, rule =>
        {
            rule.AppendMissing(keys);
            int a = rule.Order.IndexOf(account.Key), b = rule.Order.IndexOf(keys[i + offset]);
            (rule.Order[a], rule.Order[b]) = (rule.Order[b], rule.Order[a]);
        });
    }

    public bool IsActive(Account account)
    {
        if (!account.IsTerminalAccount) return account.IsCurrent;
        return TerminalDefaults.TryGetValue(account.Provider, out var key) ? account.Key == key :
            !account.Provider.UsesOpenCode() && account.IsCurrent;
    }

    /// Saved keys are monitored by default even before a CLI key is selected.
    public bool Monitors(Account account) => account.Provider.UsesOpenCode() && KeyStore.Owns(account) && !TerminalDefaults.ContainsKey(account.Provider) || IsActive(account);

    public void SelectTerminalAccount(Account account)
    {
        if (!account.IsTerminalAccount) return;
        if (account.Provider.UsesHome() && account.Home == null) TerminalDefaults.Remove(account.Provider);
        else TerminalDefaults[account.Provider] = account.Key;
    }

    public void ForgetTerminalAccount(Account account)
    {
        TerminalAccounts.Remove(account.Key);
        if (TerminalRules.TryGetValue(account.Provider, out var rule)) rule.Order.RemoveAll(key => key == account.Key);
        if (TerminalDefaults.GetValueOrDefault(account.Provider) == account.Key) TerminalDefaults.Remove(account.Provider);
    }

    public bool CountsTokens { get; set; } = true;
    public bool ChecksForUpdates { get; set; } = true;
    public DateTimeOffset? LastUpdateCheck { get; set; }
    public UpdateChecker.Release? LatestRelease { get; set; }

    private static string File => Path.Combine(Paths.Support, "settings.json");
    public static Settings Load() => Files.Load<Settings>(File) ?? new();
    public void Save() => Files.Save(File, this);
    /// Snapshot for background work.
    public Settings Copy() => JsonSerializer.Deserialize<Settings>(JsonSerializer.Serialize(this))!;

    /// Account directories created by QuotaKite.
    public static IEnumerable<string> AddedHomes(Provider provider)
    {
        try { return Directory.GetDirectories(Paths.Accounts(provider)).Order(StringComparer.Ordinal); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return []; }
    }
}

/// Priority is independent of permission to share a session and of the launch account.
public sealed class SwitchingRule
{
    public bool Enabled { get; set; }
    public bool Custom { get; set; }
    public List<string> Order { get; set; } = [];

    public void AppendMissing(IEnumerable<string> keys) => Order = Order.Concat(keys).Distinct().ToList();

    public IEnumerable<Account> Ordered(IEnumerable<Account> accounts) => !Custom ? accounts :
        accounts.OrderBy(a => Order.IndexOf(a.Key) is >= 0 and var rank ? rank : Order.Count);
}

/// Last known quota readings for display at launch.
public static class Cache
{
    private static string File => Path.Combine(Paths.Support, "cache.json");
    public static Dictionary<string, Reading> Load()
    {
        var readings = Files.Load<Dictionary<string, Reading>>(File) ?? [];
        // Older versions appended the billing summary to weekly Cursor readings.
        foreach (var (key, reading) in readings)
            if (key.StartsWith("Cursor:", StringComparison.Ordinal) && reading.Windows is [{ Kind: Kind.Weekly } weekly, { Kind: Kind.Monthly }])
                readings[key] = reading with { Windows = [weekly] };
        return readings;
    }
    public static void Save(Dictionary<string, Reading> readings) => Files.Save(File, readings);
}
