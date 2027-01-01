using System.Text.Json;

namespace QuotaKite.Tests;

public sealed class HandoffTests
{
    private readonly Account a = new(Provider.Claude, "a", "A", null, true);
    private readonly Account b = new(Provider.Claude, "b", "B", "/b", false);
    private readonly Account c = new(Provider.Claude, "c", "C", "/c", false);
    private const string Id = "77777777-1111-4444-8888-222222222222";

    [Fact]
    public void LegacySwitchMigratesAndToolsRemainIndependent()
    {
        const string json = """{"TerminalAutoSwitch":true,"TerminalAccounts":["Claude:a","Claude:b","Codex:a","Codex:b"]}""";
        var settings = JsonSerializer.Deserialize<Settings>(json)!;
        var x = new Account(Provider.Codex, "a", "A", null, true);
        var y = new Account(Provider.Codex, "b", "B", "/b", false);
        Account[] group = [a, b, x, y];
        Assert.All(TerminalAgent.Providers, tool => Assert.True(settings.Switching(tool).Enabled));
        settings.UpdateSwitching(Provider.Claude, rule => rule.Enabled = false);
        settings = settings.Copy();
        Assert.False(settings.TerminalAutoSwitch);
        Assert.Equal([x, y], Handoff.Accounts(settings, _ => group));
        Assert.Equal(group, Handoff.Shared(settings, _ => group));
        Assert.Equal(b, Handoff.ManualTarget(b.Key, a, Handoff.Shared(settings, _ => group)));
        foreach (var tool in TerminalAgent.Providers)
        {
            var fresh = new Settings();
            fresh.UpdateSwitching(tool, rule => rule.Enabled = true);
            Assert.Equal([tool], TerminalAgent.Providers.Where(p => fresh.Switching(p).Enabled));
        }
    }

    [Fact]
    public void PriorityIsPersistentAndSkipsIneligibleAccounts()
    {
        Account[] group = [a, b, c];
        var settings = new Settings { TerminalAccounts = [a.Key, b.Key, c.Key] };
        settings.SetCustomOrder(true, Provider.Claude, group);
        settings.Move(b, -1, group);
        settings.Move(b, -1, group);
        settings.UpdateSwitching(Provider.Claude, rule => rule.Enabled = true);
        settings = settings.Copy();
        Assert.Equal([b, a, c], settings.Approved(Provider.Claude, [c, b, a]));
        Assert.True(settings.IsActive(a));
        List<string> queried = [];
        Account? Next(double? used, HashSet<string>? visited = null)
        {
            queried.Clear();
            return Handoff.Next(a, Handoff.Accounts(settings, _ => [a, c, b]), visited ?? [], true, account =>
            {
                queried.Add(account.Id);
                return account == b ? used : 10;
            }, settings.Switching(Provider.Claude));
        }
        Assert.Equal(b, Next(95));
        Assert.Equal(["b"], queried);
        Assert.Equal(c, Next(null));
        Assert.Equal(c, Next(100));
        Assert.Equal(c, Next(95, [b.Key]));
        Assert.Null(Next(95, [b.Key, c.Key]));
        settings.SetCustomOrder(false, Provider.Claude, group);
        Assert.Equal(c, Next(95));
        settings.SetCustomOrder(true, Provider.Claude, group);
        settings.UpdateSwitching(Provider.Claude, rule => rule.Enabled = false);
        Assert.Null(Next(95));
        settings.UpdateSwitching(Provider.Claude, rule => rule.Enabled = true);
        Assert.Equal(b, Next(95));
        settings.TerminalAccounts.Remove(b.Key);
        Assert.Equal(c, Next(95));
        settings.ForgetTerminalAccount(b);
        Assert.DoesNotContain(b.Key, settings.Switching(Provider.Claude).Order);
        settings.AllowSharing(b);
        Assert.Equal([a, c, b], settings.Approved(Provider.Claude, group));
        Assert.Equal(c, Next(95));
    }

    [Fact]
    public void AutoSwitchRequiresOptInAndKeepsSelectedAccounts()
    {
        const string old = """{"TerminalAccounts":["Claude:a","Claude:b"]}""";
        var settings = JsonSerializer.Deserialize<Settings>(old)!;
        Account[] Approved() => Handoff.Accounts(settings, _ => [a, b, c]);
        Assert.False(new Settings().TerminalAutoSwitch);
        Assert.Empty(Approved());

        settings.TerminalAutoSwitch = true;
        settings = settings.Copy();
        Assert.Equal([a, b], Approved());
        settings.TerminalAutoSwitch = false;
        settings = settings.Copy();
        Assert.Empty(Approved());
        Assert.True(settings.TerminalAccounts.SetEquals([a.Key, b.Key]));

        settings.TerminalAutoSwitch = true;
        Assert.Equal([a, b], Approved());
        settings.TerminalAccounts = [a.Key];
        Assert.Empty(Approved());
    }

    [Fact]
    public void ManualChoiceIsPerToolAndIndependentOfSessionSharing()
    {
        var codex = new Account(Provider.Codex, "b", "B", "/codex", false);
        var desktop = new Account(Provider.Claude, "desktop", "App", null, true, IsDesktop: true);
        var cursor = new Account(Provider.Cursor, "b", "B", "/cursor", false);
        var settings = new Settings();
        Handoff.Launch? Launch(Provider provider) => Handoff.Plan(provider, settings, _ => [desktop, a, b, c, codex]);
        settings.SelectTerminalAccount(desktop);
        settings.SelectTerminalAccount(cursor);
        Assert.Empty(settings.TerminalDefaults);
        Assert.Equal(new Handoff.Launch(), Launch(Provider.Claude));

        settings.SelectTerminalAccount(b);
        settings.SelectTerminalAccount(codex);
        settings = settings.Copy();
        Assert.Equal(new Handoff.Launch(b), Launch(Provider.Claude));
        Assert.Equal(new Handoff.Launch(codex), Launch(Provider.Codex));
        Assert.False(settings.IsActive(a));
        Assert.True(settings.IsActive(b));
        Assert.Empty(settings.TerminalAccounts);
        Assert.False(settings.TerminalAutoSwitch);

        settings.TerminalAutoSwitch = true;
        settings.TerminalAccounts = [a.Key, c.Key, codex.Key];
        Assert.Equal(new Handoff.Launch(b), Launch(Provider.Claude));
        Assert.Equal(new Handoff.Launch(codex), Launch(Provider.Codex));
        settings.TerminalAccounts.Add(b.Key);
        Assert.Equal(new Handoff.Launch(b, true), Launch(Provider.Claude));
        settings.SelectTerminalAccount(a);
        Assert.Equal(new Handoff.Launch(a, true), Launch(Provider.Claude));
        Assert.Equal(new Handoff.Launch(codex), Launch(Provider.Codex));
        settings.ForgetTerminalAccount(codex);
        Assert.Equal(new Handoff.Launch(), Launch(Provider.Codex));
        Assert.True(settings.TerminalAccounts.SetEquals([a.Key, b.Key, c.Key]));
    }

    [Fact]
    public void MissingManualChoiceNeverUsesAnotherSignIn()
    {
        var settings = new Settings();
        settings.SelectTerminalAccount(b);
        var desktop = b with { IsDesktop = true };
        Assert.Null(Handoff.Plan(Provider.Claude, settings, _ => [a, desktop]));
        settings.TerminalAutoSwitch = true;
        settings.TerminalAccounts = [a.Key, c.Key];
        Assert.Null(Handoff.Plan(Provider.Claude, settings, _ => [a, c]));
        settings.ForgetTerminalAccount(c);
        Assert.True(settings.IsActive(b));
        settings.ForgetTerminalAccount(b);
        Assert.True(settings.IsActive(a));
    }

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
        const string suffix = "\r\n# Personal settings\r\n";
        Assert.Equal(block + suffix, ShellIntegration.Edit(block + suffix, binary, true));
        Assert.Equal(text + suffix, ShellIntegration.Edit(block + suffix, binary, false));
        Assert.Contains("'C:/example user''s apps/QuotaKite.Terminal.exe'", block);
        Assert.Throws<InvalidDataException>(() => ShellIntegration.Edit(block + block, binary, false));
    }
}
