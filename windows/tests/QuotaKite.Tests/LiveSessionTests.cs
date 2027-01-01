namespace QuotaKite.Tests;

public sealed class LiveSessionTests
{
    private readonly Account a = new(Provider.Claude, "a", "A", null, true);
    private readonly Account b = new(Provider.Claude, "b", "B", "/b", false);
    private readonly Account c = new(Provider.Codex, "c", "C", "/c", false);

    [Fact]
    public void ManualContinuationDoesNotEnableAutoSwitch()
    {
        var settings = new Settings { TerminalAccounts = [a.Key, b.Key, c.Key] };
        Account[] accounts = [a, b, c];
        Assert.Equal(new Handoff.Launch(a, true), Handoff.Plan(Provider.Claude, settings, _ => accounts));
        Assert.Empty(Handoff.Accounts(settings, _ => accounts));
        var approved = Handoff.Shared(settings, _ => accounts);
        Assert.Equal(b, Handoff.ManualTarget(b.Key, a, approved));
        Assert.Equal(a, Handoff.ManualTarget(a.Key, b, approved));
        Assert.Null(Handoff.ManualTarget(c.Key, a, approved));
        Assert.Null(Handoff.ManualTarget(a.Key, a, approved));
        Assert.Null(Handoff.ManualTarget(b.Key, a, [b]));
        Assert.Null(Handoff.ManualTarget(b.Key, a, [a, b with { IsDesktop = true }]));
        settings.TerminalAccounts.Remove(b.Key);
        Assert.False(Handoff.Plan(Provider.Claude, settings, _ => accounts)!.Managed);
    }

    [Fact]
    public void ClaudeTurnKeepsAddressUntilNextPrompt()
    {
        static SessionTurn? Hook(string name, SessionTurn? previous = null, string error = "") =>
            SessionTurn.Claude(new JsonObject
            {
                ["hook_event_name"] = name, ["cwd"] = "/sample", ["session_id"] = "one",
                ["transcript_path"] = "/one.jsonl", ["error"] = error,
            }, "/sample", previous);
        var busy = Hook("UserPromptSubmit")!;
        Assert.Equal(TurnPhase.Working, busy.Phase);
        foreach (var name in new[] { "Stop", "Interrupt", "StopFailure" })
        {
            var ready = Hook(name, busy)!;
            Assert.Equal(TurnPhase.Ready, ready.Phase);
            Assert.Equal(busy.Token, ready.Token);
            Assert.NotEqual(ready.Token, Hook("UserPromptSubmit", ready)?.Token);
        }
        Assert.Equal(TurnPhase.Limited, Hook("StopFailure", busy, "rate_limit")?.Phase);
        Assert.Null(Hook("SessionStart", busy));
        Assert.Equal(busy, SessionTurn.Claude(new JsonObject
        {
            ["hook_event_name"] = "Stop", ["session_id"] = "old", ["cwd"] = "/sample", ["transcript_path"] = "/old.jsonl"
        }, "/sample", busy));
        Assert.Equal(busy, SessionTurn.Claude(new JsonObject { ["agent_id"] = "child" }, "/sample", busy));
    }

    [Fact]
    public void CodexTracksOnlyMatchingTurnAndThread()
    {
        var root = new Handoff.Checkpoint("one", "/one.jsonl", false);
        SessionTurn? Event(string method, SessionTurn? previous, string id = "turn", string thread = "one",
            string status = "completed", string error = "")
        {
            var turn = new JsonObject { ["id"] = id, ["status"] = status, ["error"] = new JsonObject { ["codexErrorInfo"] = error } };
            var parameters = new JsonObject { ["threadId"] = thread, ["turn"] = turn, ["status"] = new JsonObject { ["type"] = "active" } };
            return SessionTurn.Codex(new JsonObject { ["method"] = method, ["params"] = parameters }, root, previous);
        }
        var active = Event("thread/status/changed", null)!;
        var busy = Event("turn/started", active)!;
        Assert.Equal(TurnPhase.Working, busy.Phase);
        Assert.Equal(active.Token, busy.Token);
        Assert.Equal(busy, Event("turn/started", busy));
        Assert.Equal(busy, Event("turn/completed", busy, thread: "two"));
        Assert.Equal(busy, Event("turn/completed", busy, id: "old"));
        foreach (var status in new[] { "completed", "interrupted", "failed" })
        {
            var ready = Event("turn/completed", busy, status: status)!;
            Assert.Equal(TurnPhase.Ready, ready.Phase);
            Assert.Equal(busy.Token, ready.Token);
            Assert.Equal(ready, Event("turn/completed", ready, status: status));
            Assert.NotEqual(ready.Token, Event("turn/started", ready, id: "new")?.Token);
        }
        Assert.Equal(TurnPhase.Limited, Event("turn/completed", busy, status: "failed", error: "usageLimitExceeded")?.Phase);
    }

    [Fact]
    public void ConcurrentSessionsCancellationAndRemovedTurn()
    {
        var root = Directory.CreateTempSubdirectory();
        try
        {
            var directory = new LiveSession.Directory(root.FullName);
            var settings = new Settings { TerminalAccounts = [a.Key, b.Key, c.Key] };
            var first = new LiveSession(Guid.NewGuid(), Provider.Claude, a.Key, "first", Environment.ProcessId, true);
            var second = new LiveSession(Guid.NewGuid(), Provider.Claude, a.Key, "second", Environment.ProcessId, false);
            directory.Publish(first);
            directory.Publish(second);
            List<LiveSession.Option> Options() => directory.Options(settings, [a, b, c]);
            Assert.Equal(2, Options().Count);
            var option = Options().First(o => o.Session == first);
            Assert.Equal(b.Key, option.Destination);
            Assert.True(directory.Perform(option));
            Assert.False(directory.Perform(option));
            Assert.Equal(b.Key, directory.Requested(first.Token));
            Assert.Null(directory.Requested(second.Token));
            Assert.True(directory.Perform(Options().First(o => o.Cancel)));
            Assert.Null(directory.Requested(first.Token));
            Assert.True(directory.Perform(option));
            directory.CancelRequests(c.Key);
            Assert.Equal(b.Key, directory.Requested(first.Token));
            foreach (var key in new[] { a.Key, b.Key })
            {
                directory.CancelRequests(key);
                Assert.Null(directory.Requested(first.Token));
                Assert.True(directory.Perform(option));
            }
            directory.Remove(first.Token);
            Assert.Null(directory.Requested(first.Token));
            Assert.False(directory.Perform(option));
            Assert.Equal(second, Assert.Single(Options()).Session);
            settings.TerminalAccounts.Remove(b.Key);
            Assert.Empty(Options());
        }
        finally { root.Delete(true); }
    }
}
