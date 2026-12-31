namespace QuotaKite.Tests;

public sealed class GeminiTokenTests
{
    private const string Id = "00000000-0000-4000-8000-000000000001";
    private static readonly DateTimeOffset Now = new(new DateTime(2026, 12, 25, 12, 0, 0, DateTimeKind.Local));
    private static DateTimeOffset Yesterday => Now.AddHours(-24);
    private static string Time(DateTimeOffset date) => date.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'");

    private static JsonObject Summary(DateTimeOffset? start = null, DateTimeOffset? modified = null, int steps = 1) => new()
    {
        [Id] = new JsonObject
        {
            ["createdTime"] = Time(start ?? Now), ["lastModifiedTime"] = Time(modified ?? Now),
            ["stepCount"] = steps, ["status"] = "idle", ["summary"] = "private title",
        },
    };

    private static JsonObject Reply(string key, string model = "Gemini Neon (High)", string owner = Id, DateTimeOffset? at = null)
    {
        var chat = new JsonObject
        {
            ["modelDisplayName"] = model, ["systemPrompt"] = "private text", ["customMetadata"] = new JsonObject { ["cascade_id"] = owner },
            ["usage"] = new JsonObject
            {
                ["responseId"] = key, ["inputTokens"] = "10", ["outputTokens"] = 5, ["thinkingOutputTokens"] = "3",
                ["responseOutputTokens"] = 2, ["cacheReadTokens"] = "100", ["cacheWriteTokens"] = "2",
            },
        };
        if (at is { } time) chat["chatStartMetadata"] = new JsonObject { ["createdAt"] = Time(time) };
        return new JsonObject { ["chatModel"] = chat };
    }

    [Fact]
    public void OnlyGeminiAndOnlyOnceAcrossRestarts()
    {
        var stats = new TokenStats();
        var entries = new JsonArray(Reply("first-response"), Reply("other", "Claude"), Reply("copy", owner: "parent"), Reply("first-response"), new JsonObject());
        Assert.True(GeminiTokens.Update(stats, Summary(), Now, _ => entries));
        Assert.Equal(new Tokens(17, 100), stats.Total(Provider.Antigravity, 1, Now));
        var dir = Directory.CreateTempSubdirectory("quotakite-");
        try
        {
            var path = Path.Combine(dir.FullName, "tokens.json");
            Files.Save(path, stats);
            var stored = File.ReadAllText(path);
            foreach (var text in new[] { Id, "first-response", "private title", "private text", "Gemini Neon" }) Assert.DoesNotContain(text, stored);
            stats = Assert.IsType<TokenStats>(Files.Load<TokenStats>(path));
        }
        finally { dir.Delete(true); }
        Assert.False(GeminiTokens.Update(stats, Summary(), Now, _ => throw new InvalidOperationException("Unchanged")));
        var changed = Summary(steps: 2);
        Assert.False(GeminiTokens.Update(stats, changed, Now, _ => null));
        Assert.True(GeminiTokens.Update(stats, changed, Now, _ => new JsonArray(Reply("second"), Reply("first-response"))));
        Assert.Equal(new Tokens(34, 200), stats.Total(null, 1, Now));
        Assert.Equal([Provider.Antigravity], stats.Providers);
    }

    [Fact]
    public void MultiDayBaselineAndSubsequentDelta()
    {
        var stats = new TokenStats();
        Assert.True(GeminiTokens.Update(stats, Summary(Yesterday), Now, _ => new JsonArray(Reply("unknown"), Reply("dated", at: Yesterday))));
        Assert.Equal(0, stats.Total(null, 1, Now).All);
        Assert.Equal(117, stats.Total(null, 7, Now).All);
        Assert.True(GeminiTokens.Update(stats, Summary(Yesterday, steps: 2), Now, _ => new JsonArray(Reply("unknown"), Reply("dated", at: Yesterday), Reply("new"))));
        Assert.Equal(117, stats.Total(Provider.Antigravity, 1, Now).All);
        Assert.Equal(234, stats.Total(null, 30, Now).All);
        Assert.Equal(100, new TokenChart(stats.Snapshot(), Now).Days[^1].Amounts[Provider.Antigravity].Cached);
    }

    [Fact]
    public void CancelledOldAndMalformedSummariesDoNotFetch()
    {
        var stats = new TokenStats();
        static JsonArray Skip(string _) => throw new InvalidOperationException("Unexpected fetch");
        Assert.False(GeminiTokens.Update(stats, Summary(), Now, Skip, () => true));
        Assert.False(GeminiTokens.Update(stats, Summary(modified: Now.AddDays(-31)), Now, Skip));
        Assert.False(GeminiTokens.Update(stats, new JsonObject { [Id] = new JsonObject { ["stepCount"] = 2 } }, Now, Skip));
        Assert.Empty(stats.Providers);
    }

    [Fact]
    public void RefreshBudgetAndResume()
    {
        var stats = new TokenStats();
        var many = new JsonObject();
        for (var i = 0; i < 22; i++) many[Guid.NewGuid().ToString()] = Summary()[Id]!.DeepClone();
        var calls = 0;
        JsonArray Fetch(string owner) { calls++; return new JsonArray(Reply(owner, owner: owner)); }
        Assert.True(GeminiTokens.Update(stats, many, Now, Fetch));
        Assert.Equal(20, calls);
        Assert.True(GeminiTokens.Update(stats, many, Now, Fetch));
        Assert.Equal(22, calls);
        Assert.Equal(22 * 117, stats.Total(null, 1, Now).All);
    }
}
