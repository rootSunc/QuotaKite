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

    public sealed record Checkpoint(string Id, string Path, bool ExplicitLimit)
    {
        public bool Valid(Account account)
        {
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

    public static string Prompt => L("Continue the interrupted task. Check the current state and tool results first. Do not repeat completed actions. Ask if the outcome of an irreversible action is unclear.",
        "继续中断的任务。先核对当前状态和工具结果，不要重复已完成的操作。若无法确认不可逆操作的结果，请先询问。");

    public static bool Eligible(Provider provider, string[] arguments, Func<string, string?> variable)
    {
        string[] overrides = provider == Provider.Claude
            ? ["CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_BASE_URL",
               "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"]
            : ["CODEX_HOME", "CODEX_API_KEY", "OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN"];
        return provider is Provider.Claude or Provider.Codex && variable("QUOTAKITE_SESSION") == null &&
            !overrides.Any(key => !string.IsNullOrEmpty(variable(key))) &&
            (arguments.Length == 0 || arguments.Length == 1 && arguments[0].Contains(' ') && !arguments[0].StartsWith('-'));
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

    public static Account[] Accounts(Provider provider, Settings settings) => settings.TerminalAccounts.Count < 2 ? [] :
        Source.All[provider].Discover(settings).Where(a => settings.TerminalAccounts.Contains(a.Key) && !a.IsDesktop).DistinctBy(a => a.Key).ToArray();

    public static double? Usage(Reading? reading, DateTimeOffset now) =>
        reading != null && (now - reading.At).TotalSeconds is >= 0 and <= 900
            ? reading.Windows.Where(w => !w.IsExpired(now) && w.Used is >= 0 and <= 100).Max(w => w.Used) : null;

    public static Account? Next(Account current, Account[] accounts, HashSet<string> visited, bool explicitLimit, Func<Account, double?> usage)
    {
        if (!accounts.Any(a => a.Key == current.Key && a.Home == current.Home) || !explicitLimit && usage(current) != 100) return null;
        return accounts.Where(a => a.Provider == current.Provider && a.Key != current.Key && a.Home != current.Home && !visited.Contains(a.Key))
            .Select(a => (Account: a, Used: usage(a))).Where(item => item.Used < 100).OrderBy(item => item.Used).FirstOrDefault().Account;
    }

    public static Account? Destination(Account current, Checkpoint point, HashSet<string> visited)
    {
        var settings = Settings.Load();
        var cache = Cache.Load();
        var source = Source.All[current.Provider];
        if (!point.Valid(current)) return null;
        return Next(current, Accounts(current.Provider, settings), visited, point.ExplicitLimit, account =>
        {
            var local = source.Local(account, settings, null);
            var saved = cache.GetValueOrDefault(account.Key);
            var latest = saved == null || local?.At > saved.At ? local : saved;
            if (Usage(latest, DateTimeOffset.UtcNow) is { } value && (account != current || value == 100)) return value;
            return Usage(source.Remote(account).Reading, DateTimeOffset.UtcNow);
        });
    }
}
