namespace QuotaKite.Tests;

public sealed class HandoffTests
{
    private readonly Account a = new(Provider.Claude, "a", "A", null, true);
    private readonly Account b = new(Provider.Claude, "b", "B", "/b", false);
    private readonly Account c = new(Provider.Claude, "c", "C", "/c", false);
    private const string Id = "77777777-1111-4444-8888-222222222222";

    [Fact]
    public void OnlyInteractiveDefaultsParticipate()
    {
        Assert.Empty(new Settings().TerminalAccounts);
        Assert.True(Handoff.Eligible(Provider.Claude, [], _ => null));
        Assert.True(Handoff.Eligible(Provider.Codex, ["fix the bug"], _ => null));
        string[][] commands = [["login"], ["auth", "login"], ["-p"], ["exec", "test"], ["--remote", "ws://localhost"]];
        foreach (var args in commands) Assert.False(Handoff.Eligible(Provider.Codex, args, _ => null));
        foreach (var key in new[] { "ANTHROPIC_API_KEY", "CLAUDE_CONFIG_DIR", "QUOTAKITE_SESSION" })
            Assert.False(Handoff.Eligible(Provider.Claude, [], name => name == key ? "x" : null));
        Assert.False(Handoff.Eligible(Provider.Codex, [], name => name == "CODEX_HOME" ? "/custom" : null));
    }

    [Fact]
    public void RequiresApprovedSourceAndFreshQuotaWithoutCycles()
    {
        var other = new Account(Provider.Codex, "d", "D", "/d", false);
        Account? Next(Account[] accounts, HashSet<string>? visited = null, bool explicitLimit = true, double current = 90) =>
            Handoff.Next(a, accounts, visited ?? [], explicitLimit, x => x.Id switch { "a" => current, "b" => 60, "c" => 15, "d" => 1, _ => null });
        Assert.Null(Next([b, c]));
        Assert.Null(Next([a, other]));
        Assert.Null(Next([a, b], explicitLimit: false));
        Assert.Equal(b, Next([a, b], explicitLimit: false, current: 100));
        Assert.Equal(c, Next([a, b, c, other]));
        Assert.Equal(b, Next([a, b, c], [c.Key]));
        Assert.Null(Next([a, b, c], [c.Key, b.Key]));
        foreach (var used in new double?[] { null, 100 }) Assert.Null(Handoff.Next(a, [a, b], [], true, _ => used));
        var now = DateTimeOffset.UtcNow;
        var reading = new Reading([new(Kind.FiveHour, 50), new(Kind.Weekly, 100)], now);
        Assert.Equal(100, Handoff.Usage(reading, now));
        reading.Windows[1] = reading.Windows[1] with { ResetsAt = now };
        Assert.Equal(50, Handoff.Usage(reading, now));
        Assert.Null(Handoff.Usage(reading, now.AddSeconds(901)));
    }

    [Fact]
    public void OnlyTerminalUsageFailures()
    {
        var cwd = Environment.CurrentDirectory;
        var hook = new JsonObject
        {
            ["hook_event_name"] = "StopFailure", ["error"] = "rate_limit", ["session_id"] = Id,
            ["cwd"] = cwd, ["transcript_path"] = "/sample.jsonl", ["error_details"] = "429 Too Many Requests",
        };
        Assert.False(Handoff.ClaudeFailure(hook, cwd)?.ExplicitLimit);
        hook["last_assistant_message"] = "You've hit your session limit";
        Assert.True(Handoff.ClaudeFailure(hook, cwd)?.ExplicitLimit);
        Assert.Null(Handoff.ClaudeFailure(hook, cwd + "/other"));
        hook["error"] = "server_error";
        Assert.Null(Handoff.ClaudeFailure(hook, cwd));
        static bool Failed(string method, string status, string error, string thread = "one") =>
            Handoff.CodexFailure(new JsonObject
            {
                ["method"] = method, ["params"] = new JsonObject
                {
                    ["threadId"] = thread, ["turn"] = new JsonObject { ["status"] = status, ["error"] = new JsonObject { ["codexErrorInfo"] = error } },
                },
            }, "one");
        Assert.True(Failed("turn/completed", "failed", "usageLimitExceeded"));
        Assert.False(Failed("error", "failed", "usageLimitExceeded"));
        Assert.False(Failed("turn/completed", "failed", "usageLimitExceeded", "two"));
        Assert.False(Failed("turn/completed", "interrupted", "usageLimitExceeded"));
        Assert.False(Failed("turn/completed", "failed", "serverOverloaded"));
    }

    [Fact]
    public void OnlyResumeFilesInTheSelectedHome()
    {
        var root = Directory.CreateTempSubdirectory("quotakite-");
        try
        {
            var claude = new Account(Provider.Claude, "a", "", root.FullName, false);
            var codex = claude with { Provider = Provider.Codex };
            foreach (var (account, relative) in new[] { (claude, "projects/example/"), (codex, "sessions/2026/01/01/rollout-") })
            {
                var file = Path.GetFullPath(Path.Combine(root.FullName, relative + Id + ".jsonl"));
                var point = new Handoff.Checkpoint(Id, file, true);
                Assert.False(point.Valid(account));
                Files.Save(file, new { });
                Assert.True(point.Valid(account));
                Assert.False(point.Valid(b));
                if (!OperatingSystem.IsWindows())
                {
                    File.Delete(file);
                    var other = Path.Combine(root.FullName, Id + ".jsonl");
                    Files.Save(other, new { });
                    File.CreateSymbolicLink(file, other);
                    Assert.False(point.Valid(account));
                }
            }
        }
        finally { root.Delete(true); }
    }

    [Fact]
    public void ProfileChangesAreReversibleAndQuoted()
    {
        const string binary = "C:/example user's apps/QuotaKite.Terminal.exe", text = "$env:PATH = 'bin'";
        var block = ShellIntegration.Edit(text, binary, true);
        Assert.Equal(block, ShellIntegration.Edit(block, binary, true));
        Assert.Equal(text, ShellIntegration.Edit(block, binary, false));
        Assert.Contains("'C:/example user''s apps/QuotaKite.Terminal.exe'", block);
        Assert.Throws<InvalidDataException>(() => ShellIntegration.Edit(block + block, binary, false));
    }
}
