namespace QuotaKite;

/// A launch has its own chain of accounts. Never change the CLI's default sign-in.
public static class Handoff
{
    // Rust can return fully qualified Windows paths with the extended-length prefix.
    public static bool SameDirectory(string left, string right)
    {
        static string Normal(string path) => path.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase) ? @"\\" + path[8..]
            : path.StartsWith(@"\\?\", StringComparison.Ordinal) ? path[4..] : path;
        return OperatingSystem.IsWindows() ? string.Equals(Normal(left), Normal(right), StringComparison.OrdinalIgnoreCase) : left == right;
    }

    public sealed record Checkpoint(string Id, string Path, bool ExplicitLimit, string? Model = null)
    {
        public bool Valid(Account account)
        {
            if (account.Provider is Provider.Cursor or Provider.Copilot) return Path == "" && Guid.TryParseExact(Id, "D", out _);
            if (account.Provider == Provider.Antigravity) return AgentTurn.ValidTranscript(this, account.Home ?? Paths.Home);
            if (account.Provider.UsesOpenCode()) return Path == "" && AgentTurn.OpenCodeId(Id);
            if (account.Provider is not (Provider.Claude or Provider.Codex)) return false;
            var claude = account.Provider == Provider.Claude;
            var root = account.Home ?? Paths.InHome(claude ? ".claude" : ".codex");
            var folder = System.IO.Path.Combine(root, claude ? "projects" : "sessions");
            if (!Guid.TryParseExact(Id, "D", out _) || !System.IO.Path.IsPathFullyQualified(Path) || !File.Exists(Path)) return false;
            var file = new FileInfo(Path);
            if (!(claude ? file.Name == Id + ".jsonl" : file.Name.EndsWith("-" + Id + ".jsonl", StringComparison.Ordinal))
                || file.Attributes.HasFlag(FileAttributes.ReparsePoint)) return false;
            for (var dir = file.Directory; dir != null; dir = dir.Parent)
            {
                if (dir.Attributes.HasFlag(FileAttributes.ReparsePoint)) return false;
                if (SameDirectory(dir.FullName, folder)) return true;
            }
            return false;
        }
    }

    public static string Prompt => L("Check the current state and tool results first. Continue unfinished work on the current task. If complete, summarize and wait. Do not repeat completed actions. Ask if the outcome of an irreversible action is unclear.",
        "先核对当前状态和工具结果，继续当前任务中未完成的部分。若已完成，请总结并等待。不要重复已完成的操作。若无法确认不可逆操作的结果，请先询问。");

    public static bool Eligible(Provider provider, string[] arguments, Func<string, string?> variable)
    {
        return TerminalAgent.Eligible(provider, arguments, variable);
    }

    public static Checkpoint? ClaudeFailure(JsonObject? evt, string cwd)
    {
        if (Str(evt?["hook_event_name"]) != "StopFailure" || Str(evt!["error"]) != "rate_limit" ||
            Str(evt["cwd"]) is not { } dir || !SameDirectory(dir, cwd) ||
            Str(evt["session_id"]) is not { } id || Str(evt["transcript_path"]) is not { } path) return null;
        var message = Str(evt["error_details"]) + " " + Str(evt["last_assistant_message"]);
        string[] limits = ["usage limit reached", "hit your limit", "hit your usage limit", "hit your session limit", "weekly limit reached", "session limit reached"];
        return new(id, path, limits.Any(limit => message.Contains(limit, StringComparison.OrdinalIgnoreCase)));
    }

    public static bool CodexFailure(JsonObject evt, string thread)
    {
        var parameters = Obj(evt["params"]);
        var turn = Obj(parameters?["turn"]);
        return Str(evt["method"]) == "turn/completed" && Str(parameters?["threadId"]) == thread && Str(turn?["status"]) == "failed"
            && Str(Obj(turn?["error"])?["codexErrorInfo"]) == "usageLimitExceeded";
    }

    public sealed record Launch(Account? Account = null, bool Managed = false);

    /// Resolve the saved identity against today's sign-ins. A missing selection must not
    /// send the user's next prompt to a different account.
    public static Launch? Plan(Provider provider, Settings settings, Func<Settings, IEnumerable<Account>> discover)
    {
        var manual = settings.TerminalDefaults.ContainsKey(provider);
        if (!manual && settings.TerminalAccounts.Count(key => key.StartsWith(provider + ":", StringComparison.Ordinal)) < 2) return new Launch();
        var group = discover(settings).Where(a => a.Provider == provider && a.IsTerminalAccount).DistinctBy(a => a.Key).ToArray();
        if (group.FirstOrDefault(settings.IsActive) is not { } start) return manual ? null : new Launch();
        var approved = Shared(settings, _ => group);
        var managed = approved.Contains(start) && approved.Any(start.CanContinue);
        return new Launch(manual || managed || provider is Provider.Claude or Provider.Codex ? start : null, managed);
    }

    public static Account[] Accounts(Provider provider, Settings settings) =>
        settings.Switching(provider).Enabled ? Accounts(settings, Source.All[provider].Discover) : [];

    public static Account[] Accounts(Settings settings, Func<Settings, IEnumerable<Account>> discover) =>
        Shared(settings, discover).Where(a => settings.Switching(a.Provider).Enabled).ToArray();

    /// Manual continuation uses the same approval list, even when automatic recovery is off.
    public static Account[] Shared(Settings settings, Func<Settings, IEnumerable<Account>> discover)
    {
        if (settings.TerminalAccounts.Count < 2) return [];
        return discover(settings).Where(a => settings.TerminalAccounts.Contains(a.Key) && a.IsTerminalAccount).DistinctBy(a => a.Key).ToArray();
    }

    public static Account? ManualTarget(string key, Account current, Account[] approved) =>
        !current.IsTerminalAccount || !approved.Contains(current) ? null :
        approved.FirstOrDefault(a => a.Key == key && current.CanContinue(a));

    public static double? Usage(Reading? reading, DateTimeOffset now, Provider? provider = null, string? model = null)
    {
        if (reading == null || (now - reading.At).TotalSeconds is < 0 or > 900) return null;
        var windows = reading.Windows.Where(w => !w.IsExpired(now)).ToArray();
        if (provider == Provider.Antigravity)
        {
            if (AntigravitySource.Group(model) is not { } group) return null;
            windows = windows.Where(w => w.Group == group).ToArray();
        }
        else if (provider == Provider.GLM) windows = windows.Where(w => w.Group != "MCP").ToArray();
        // Copilot's parser returns a null percentage only for an unlimited plan.
        else if (provider == Provider.Copilot && windows is [{ Kind: Kind.Monthly, Used: null }]) return 0;
        return windows.Where(w => w.Used is >= 0 and <= 100).Max(w => w.Used);
    }

    public static Account? Next(Account current, Account[] accounts, HashSet<string> visited, bool explicitLimit, Func<Account, double?> usage,
        SwitchingRule? rule = null)
    {
        if (!current.IsTerminalAccount || !accounts.Contains(current) || !explicitLimit && usage(current) != 100) return null;
        var candidates = (rule?.Ordered(accounts) ?? accounts).Where(a => current.CanContinue(a) && !visited.Contains(a.Key))
            .Select(a => (Account: a, Used: usage(a))).Where(item => item.Used is >= 0 and < 100);
        return rule?.Custom == true ? candidates.FirstOrDefault().Account : candidates.OrderBy(item => item.Used).FirstOrDefault().Account;
    }

    public static Account? Destination(Account current, Checkpoint point, HashSet<string> visited)
    {
        var settings = Settings.Load();
        var rule = settings.Switching(current.Provider);
        if (!rule.Enabled || !point.Valid(current)) return null;
        var cache = Cache.Load();
        var source = Source.All[current.Provider];
        double? Quota(Reading? reading) => Usage(reading, DateTimeOffset.UtcNow, current.Provider, point.Model);
        return Next(current, Accounts(current.Provider, settings), visited, point.ExplicitLimit, account =>
        {
            // A generic stop error needs a live quota check, even if a cached window was full.
            if (account != current || account.Provider is Provider.Claude or Provider.Codex)
            {
                var local = source.Local(account, settings, null);
                var saved = cache.GetValueOrDefault(account.Key);
                var latest = saved == null || local?.At > saved.At ? local : saved;
                if (Quota(latest) is { } value && (account != current || value == 100)) return value;
            }
            return Quota(source.Remote(account).Reading);
        }, rule);
    }
}
