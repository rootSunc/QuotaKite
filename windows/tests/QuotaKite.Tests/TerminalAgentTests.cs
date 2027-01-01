namespace QuotaKite.Tests;

public sealed class TerminalAgentTests
{
    private const string Id = "0176445c-c62d-4ed1-b94a-1257f58a0848";

    [Fact]
    public void ShellUpgradeAndExplicitCredentials()
    {
        var path = Path.GetTempFileName();
        try
        {
            var old = "keep\r\n# >>> QuotaKite terminal >>>\r\nold\r\n# <<< QuotaKite terminal <<<\r\n";
            File.WriteAllText(path, old);
            var shell = new ShellIntegration(path);
            Assert.True(shell.NeedsUpdate);
            var block = ShellIntegration.Edit(old, "C:/Quota Kite", true);
            File.WriteAllText(path, block);
            Assert.False(shell.NeedsUpdate);
            Assert.Equal("keep", ShellIntegration.Edit(block, "C:/Quota Kite", false));
            foreach (var command in new[] { "agent", "cursor-agent", "copilot", "agy", "opencode" })
                Assert.Contains($"function global:{command} {{", block);
        }
        finally { File.Delete(path); }

        foreach (var (command, provider, key) in new[] { ("cursor-agent", Provider.Cursor, "CURSOR_AUTH_TOKEN"), ("agent", Provider.Cursor, "CURSOR_API_ENDPOINT"),
            ("agy", Provider.Antigravity, "GEMINI_API_KEY"), ("copilot", Provider.Copilot, "GH_TOKEN") })
        {
            Assert.Equal(provider, TerminalAgent.Resolve(command, []));
            Assert.True(Handoff.Eligible(provider, [], _ => null));
            Assert.False(Handoff.Eligible(provider, [], name => name == key ? "sample" : null));
            Assert.False(Handoff.Eligible(provider, ["login"], _ => null));
            Assert.False(Handoff.Eligible(provider, ["--resume", Id], _ => null));
        }
        Assert.Null(TerminalAgent.Resolve("grok", []));
    }

    [Fact]
    public void TerminalChoicesAndConsent()
    {
        foreach (var provider in new[] { Provider.Cursor, Provider.Copilot, Provider.Antigravity, Provider.Kimi, Provider.GLM, Provider.OpenCodeGo })
        {
            var settings = new Settings();
            var suffix = provider == Provider.GLM ? "@api.z.ai" : "";
            var a = new Account(provider, "key-one" + suffix, "A", null, true);
            var b = new Account(provider, "key-two" + suffix, "B", provider.UsesHome() ? "/b" : null, false);
            Account[] accounts = [a, b];
            Handoff.Launch? Plan() => Handoff.Plan(provider, settings, _ => accounts);
            Assert.Equal(new Handoff.Launch(), Plan());
            if (provider.UsesOpenCode())
            {
                Assert.True(settings.Monitors(a));
                Assert.False(settings.IsActive(a));
            }
            settings.SelectTerminalAccount(b);
            Assert.Equal(new Handoff.Launch(b), Plan());
            settings.TerminalAccounts = [a.Key, b.Key];
            Assert.Equal(new Handoff.Launch(b, true), Plan());
            Assert.Equal(a, Handoff.ManualTarget(a.Key, b, accounts));
            Assert.Empty(Handoff.Accounts(settings, _ => accounts));
            settings.TerminalAutoSwitch = true;
            var approved = Handoff.Accounts(settings, _ => accounts);
            Assert.Equal(accounts, approved);
            Account? Next(double used, HashSet<string>? visited = null) =>
                Handoff.Next(a, approved, visited ?? [], false, account => account == a ? used : 10);
            Assert.Null(Next(99));
            Assert.Equal(b, Next(100));
            Assert.Null(Next(100, [b.Key]));
            Assert.Null(Handoff.ManualTarget(a.Key, b, [a]));
            Assert.Null(Handoff.Plan(provider, settings, _ => [a]));
            settings.ForgetTerminalAccount(b);
            Assert.Equal(new Handoff.Launch(), Plan());
        }
    }

    [Fact]
    public void OpenCodeModelAndServiceIsolation()
    {
        foreach (var (service, provider) in new[] { ("opencode-go", Provider.OpenCodeGo), ("kimi-code-plan-cn", Provider.Kimi),
            ("kimi-for-coding", Provider.Kimi), ("zai-coding-plan", Provider.GLM), ("zhipuai-coding-plan", Provider.GLM) })
        {
            string[] args = ["-m", service + "/model"];
            Assert.Equal(provider, TerminalAgent.Resolve("opencode", args));
            Assert.True(Handoff.Eligible(provider, args, _ => null));
            Assert.False(Handoff.Eligible(provider, args, name => name == "OPENCODE_CONFIG_CONTENT" ? "{}" : null));
        }
        string[][] other = [[], ["run"], ["--model", "custom/model"], ["-m", "opencode-go/"], ["-m", "opencode-go/model", "--auto"]];
        foreach (var args in other) Assert.Null(TerminalAgent.Resolve("opencode", args));
        var a = new Account(Provider.GLM, "key-one@api.z.ai", "A", null, false);
        var b = new Account(Provider.GLM, "key-two@open.bigmodel.cn", "B", null, false);
        Assert.Null(Handoff.ManualTarget(b.Key, a, [a, b]));
        Assert.Null(Handoff.Next(a, [a, b], [], true, _ => 5));
        Assert.False(new Account(Provider.Kimi, "detected", "C", null, true).IsTerminalAccount);
    }

    [Fact]
    public void ScopedTurnEvents()
    {
        foreach (var (start, stop, field) in new[] { ("beforeSubmitPrompt", "stop", "conversation_id"),
            ("userPromptSubmitted", "agentStop", "sessionId"), ("openCodePrompt", "openCodeIdle", "sessionID") })
        {
            var session = field == "sessionID" ? "ses_d31b21f2cffe8ft1765EHITMOW" : Id;
            var data = new JsonObject { [field] = session, ["generation_id"] = "turn" };
            if (field == "conversation_id") data["workspace_roots"] = new JsonArray("/project");
            else data["cwd"] = "/project";
            SessionTurn? Hook(string name, SessionTurn? previous) => AgentTurn.Read(name, data, "/project", previous);
            Assert.Null(Hook(stop, null));
            var busy = Hook(start, null)!;
            Assert.Equal(TurnPhase.Working, busy.Phase);
            data["generation_id"] = "old";
            Assert.Equal(busy, Hook(stop, busy));
            data["generation_id"] = "turn";
            var ready = Hook(stop, busy)!;
            Assert.Equal(TurnPhase.Ready, ready.Phase);
            Assert.Equal(busy.Token, ready.Token);
            Assert.NotEqual(ready.Token, Hook(start, ready)?.Token);
            Assert.Null(Hook("sessionEnd", ready));
            data[field] = "../other";
            Assert.Null(Hook(start, ready));
        }
    }

    [Fact]
    public void AntigravityWaitsForToolsAndValidatesTranscript()
    {
        var root = Directory.CreateTempSubdirectory();
        try
        {
            var file = Path.Combine(root.FullName, ".gemini", "antigravity-cli", "brain", Id, ".system_generated", "logs", "transcript_full.jsonl");
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            File.WriteAllText(file, "sample");
            var data = new JsonObject { ["conversation_id"] = Id, ["cwd"] = "/project", ["transcript_path"] = file, ["agent_state"] = "working" };
            SessionTurn? Tick(SessionTurn? previous) => AgentTurn.Read("agy", data, "/project", previous);
            var busy = Tick(null)!;
            data["agent_state"] = "idle";
            data["task_count"] = 1;
            Assert.Equal(busy, Tick(busy));
            data["task_count"] = 0;
            var ready = Tick(busy)!;
            Assert.Equal(TurnPhase.Ready, ready.Phase);
            Assert.Equal(ready.Token, busy.Token);
            Assert.True(AgentTurn.ValidTranscript(ready.Point, root.FullName));
            Assert.False(AgentTurn.ValidTranscript(ready.Point, "/other"));
            data["pending_input_count"] = 1;
            Assert.Null(Tick(ready));
        }
        finally { root.Delete(true); }
    }

    [Fact]
    public void AutoSwitchUsesTheModelsQuota()
    {
        var now = DateTimeOffset.UtcNow;
        var groups = new Reading([new(Kind.Weekly, 100, Group: "Gemini"), new(Kind.FiveHour, 45, Group: "Claude/GPT")], now);
        Assert.Equal(100, Handoff.Usage(groups, now, Provider.Antigravity, "gemini-4-neon"));
        Assert.Equal(45, Handoff.Usage(groups, now, Provider.Antigravity, "claude-sonnet"));
        Assert.Equal(45, Handoff.Usage(groups, now, Provider.Antigravity, "gpt-5"));
        Assert.Null(Handoff.Usage(groups, now, Provider.Antigravity, "unknown"));
        var glm = new Reading([new(Kind.Monthly, 100, Group: "MCP"), new(Kind.Weekly, 30)], now);
        Assert.Equal(30, Handoff.Usage(glm, now, Provider.GLM));
        var unlimited = new Reading([new(Kind.Monthly, null)], now);
        Assert.Equal(0, Handoff.Usage(unlimited, now, Provider.Copilot));
        Assert.Null(Handoff.Usage(unlimited, now, Provider.GLM));

        var data = new JsonObject
        {
            ["conversation_id"] = Id, ["cwd"] = "/project", ["transcript_path"] = "/sample",
            ["model"] = new JsonObject { ["id"] = "gemini-4-neon" }, ["agent_state"] = "working"
        };
        SessionTurn? Tick(SessionTurn? previous) => AgentTurn.Read("agy", data, "/project", previous);
        var busy = Tick(null)!;
        data["agent_state"] = "error";
        Assert.Equal(TurnPhase.Ready, Tick(null)?.Phase);
        var failure = Tick(busy)!;
        Assert.Equal(TurnPhase.Limited, failure.Phase);
        Assert.Equal(failure, Tick(failure));
        Assert.False(failure.Point.ExplicitLimit);
        Assert.Equal("gemini-4-neon", failure.Point.Model);
        data["tool_confirmation_pending"] = true;
        Assert.Equal(busy, Tick(busy));
    }

    [Fact]
    public void CursorConnectionPreservesExistingHooks()
    {
        var root = Directory.CreateTempSubdirectory();
        try
        {
            var file = Path.Combine(root.FullName, "hooks.json");
            var hooks = new CursorHooks(file, "C:/Quota Kite.exe");
            hooks.SetInstalled(true);
            Assert.True(hooks.Installed);
            hooks.SetInstalled(false);
            Assert.False(hooks.Installed);
            var sample = """{"version":1,"hooks":{"stop":[{"command":"existing"}]},"other":true}""";
            File.WriteAllText(file, sample);
            hooks.SetInstalled(true);
            hooks.SetInstalled(true);
            Assert.Equal(2, Files.ReadJson(file)!["hooks"]!["stop"]!.AsArray().Count);
            hooks.SetInstalled(false);
            Assert.True(System.Text.Json.Nodes.JsonNode.DeepEquals(Files.ReadJson(file), Json.Parse(sample)));
            File.WriteAllText(file, "invalid");
            Assert.Throws<InvalidDataException>(() => hooks.SetInstalled(true));
            Assert.Equal("invalid", File.ReadAllText(file));
        }
        finally { root.Delete(true); }
    }

    [Fact]
    public void OnlyFailedCursorTurnRequestsQuotaCheck()
    {
        var data = new JsonObject { ["conversation_id"] = Id, ["cwd"] = "/project", ["generation_id"] = "current" };
        var turn = AgentTurn.Read("beforeSubmitPrompt", data, "/project", null)!;
        SessionTurn? Stop(string status)
        {
            data["status"] = status;
            return AgentTurn.Read("stop", data, "/project", turn);
        }
        Assert.Equal(TurnPhase.Ready, Stop("aborted")?.Phase);
        Assert.Equal(TurnPhase.Ready, Stop("completed")?.Phase);
        Assert.Equal(TurnPhase.Limited, Stop("error")?.Phase);
        Assert.False(Stop("error")?.Point.ExplicitLimit);
        data["generation_id"] = "old";
        Assert.Equal(turn, Stop("error"));
    }

    [Fact]
    public void CopilotWaitsForTerminalModelFailure()
    {
        var data = new JsonObject { ["sessionId"] = Id, ["cwd"] = "/project", ["timestamp"] = 1798758831212, ["errorContext"] = "tool_execution" };
        var turn = AgentTurn.Read("userPromptSubmitted", data, "/project", null)!;
        SessionTurn? Error() => AgentTurn.Read("errorOccurred", data, "/project", turn);
        Assert.Equal(turn, Error());
        data["errorContext"] = "model_call";
        data["recoverable"] = true;
        var pending = Error()!;
        Assert.True(pending.Busy);
        SessionTurn End(object fields, string suffix = "", string stamp = "2026-12-31T23:13:51.223Z")
        {
            var evt = new { type = "session.error", timestamp = stamp, data = fields };
            return CopilotFailure.Completion(pending, System.Text.Json.JsonSerializer.Serialize(evt) + suffix);
        }
        var quota = new { errorType = "quota", errorCode = "quota_exceeded" };
        var limited = End(quota, "\n{\"type\":\"session.usage_checkpoint\"}\n");
        Assert.Equal(TurnPhase.Limited, limited.Phase);
        Assert.Equal(turn.Token, limited.Token);
        Assert.True(limited.Point.ExplicitLimit);
        Assert.Equal(limited, End(new { errorType = "query", statusCode = 402, providerErrorCode = "quota_exceeded" }));
        Assert.Equal(pending, End(quota, stamp: "2026-12-31T23:13:51.210Z"));
        Assert.Equal(pending, End(quota, "\n{\"type\":\"assistant.turn_start\"}"));
        Assert.Equal(TurnPhase.Ready, End(new { errorType = "quota", errorCode = "billing_not_configured" }).Phase);
        Assert.Equal(pending, End(new { errorType = "rate_limit", eligibleForAutoSwitch = true }));
        Assert.Equal(TurnPhase.Ready, End(new { errorType = "authentication" }).Phase);
    }

    [Fact]
    public void OpenCodeWaitsForIdleOrBackoff()
    {
        var data = new JsonObject { ["sessionID"] = "ses_d31b21f2cffe8ft1765EHITMOW", ["cwd"] = "/project" };
        SessionTurn? Hook(string name, SessionTurn? previous) => AgentTurn.Read(name, data, "/project", previous);
        var turn = Hook("openCodePrompt", null)!;
        var retry = Hook("openCodeRetry", turn)!;
        Assert.True(retry.Busy);
        Assert.Equal(TurnPhase.Retrying, retry.Phase);
        Assert.Equal(turn, Hook("openCodeBusy", retry));
        data["failure"] = "check";
        Assert.Equal(TurnPhase.Limited, Hook("openCodeIdle", retry)?.Phase);
        Assert.False(Hook("openCodeIdle", retry)?.Point.ExplicitLimit);
        data["failure"] = "quota";
        var limited = Hook("openCodeIdle", turn)!;
        Assert.True(limited.Point.ExplicitLimit);
        data["failure"] = null;
        Assert.Equal(limited, Hook("openCodeIdle", limited));
        Assert.Equal(TurnPhase.Ready, Hook("openCodeIdle", turn)?.Phase);
    }
}
