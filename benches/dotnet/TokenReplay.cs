using QuotaKite;

static class TokenReplay
{
    // Use the shipping parsers and persistence classes with recorded responses.
    public static void Run(string stage, string root, TokenLog[] logs, DateTimeOffset now)
    {
        var seed = stage == "tokens-seed";
        var path = Path.Combine(root, "QuotaKite", "tokens.json");
        var stats = seed ? new TokenStats() : Files.Load<TokenStats>(path)!;
        var day = TokenStats.Day(0, now);
        var summaries = Files.ReadJson(Path.Combine(root, "gemini", "summaries.json"))!["trajectorySummaries"]!.AsObject();
        var changed = GeminiTokens.Update(stats, summaries, now, id =>
        {
            if (!seed) throw new InvalidDataException("Rust changed the revision key");
            return Files.ReadJson(Path.Combine(root, "gemini", id + ".json"))!["generatorMetadata"]!.AsArray();
        });
        if (changed != seed) throw new InvalidDataException("Unexpected Gemini revision");
        if (seed)
        {
            Dictionary<string, Tokens> days = [];
            var page = Files.ReadJson(Path.Combine(root, "cursor", "1.json"))!;
            if (CursorSource.AddUsage(page, days) != 1 || !stats.UpdateOfficial(now.AddHours(-1), _ => days))
                throw new InvalidDataException("Cursor usage");
        }
        else if (stats.Official[day] != new Tokens(24, 200) || stats.Total(Provider.Antigravity, 1, now).All != 234 ||
                 stats.Gemini.Values.Single().Replies.Count != 2) throw new InvalidDataException("Checkpoint mismatch");
        if (!stats.Scan(logs, now) || stats.Files.Count != 6) throw new InvalidDataException("Local logs");
        Files.Save(path, stats);
    }
}
