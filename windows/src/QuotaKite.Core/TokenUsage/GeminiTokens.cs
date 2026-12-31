using System.Diagnostics;
using System.Security.Cryptography;
using System.Text;

namespace QuotaKite;

/// Antigravity returns all generations on every change. Save only digests with the daily totals.
public sealed record GeminiCheckpoint(string Day, string Revision, HashSet<string> Replies);

public static class GeminiTokens
{
    private static string Digest(string text) => Convert.ToBase64String(SHA256.HashData(Encoding.UTF8.GetBytes(text)), 0, 12);

    private sealed record Conversation(string Id, string Key, string Revision, DateTimeOffset Modified, string Day, bool SingleDay);

    private static Conversation? Summary(string id, JsonObject? summary)
    {
        if (!Guid.TryParseExact(id, "D", out _) || Str(summary?["lastModifiedTime"]) is not { } stamp || IsoDate(stamp) is not { } modified) return null;
        var day = TokenStats.Day(modified.LocalDateTime);
        var singleDay = IsoDate(summary!["createdTime"]) is { } start && TokenStats.Day(start.LocalDateTime) == day;
        var revision = Digest($"{stamp}/{Num(summary["stepCount"]) ?? 0}/{Str(summary["status"])}");
        return new(id, Digest(id), revision, modified, day, singleDay);
    }

    /// Called only on the token counter's background thread.
    public static bool Scan(TokenStats stats, CancellationToken cancel)
    {
        if (cancel.IsCancellationRequested) return false;
        using var hub = AntigravityHub.Connect();
        if (hub?.Summaries(cancel) is not { } summaries) return false;
        var clock = Stopwatch.StartNew();
        return Update(stats, summaries, DateTimeOffset.UtcNow, id => hub.Generations(id, cancel),
            () => cancel.IsCancellationRequested || clock.Elapsed.TotalSeconds >= 2);
    }

    public static bool Update(TokenStats stats, JsonObject summaries, DateTimeOffset now, Func<string, JsonArray?> fetch, Func<bool>? cancelled = null)
    {
        var oldest = TokenStats.Day(TokenStats.Span - 1, now);
        var pending = summaries.Select(pair => Summary(pair.Key, Obj(pair.Value))).OfType<Conversation>()
            .Where(item => item.Modified <= now && string.CompareOrdinal(item.Day, oldest) >= 0
                && stats.Gemini.GetValueOrDefault(item.Key)?.Revision != item.Revision)
            .OrderByDescending(item => item.Modified).Take(20);
        var changed = false;
        foreach (var item in pending)
        {
            if (cancelled?.Invoke() == true) break;
            if (fetch(item.Id) is not { } entries) continue;
            var previous = stats.Gemini.GetValueOrDefault(item.Key);
            var replies = previous?.Replies ?? [];
            foreach (var entry in entries.OfType<JsonObject>())
            {
                if (Obj(entry["chatModel"]) is not { } model || Reply(model, item.Id) is not { } sample || !replies.Add(sample.Id)) continue;
                // Older hubs omit per-call times. Baseline a first, multi-day snapshot.
                var date = sample.At is { } at ? TokenStats.Day(at.LocalDateTime) : item.SingleDay || previous != null ? item.Day : null;
                if (date == null || string.CompareOrdinal(date, oldest) < 0 || string.CompareOrdinal(date, item.Day) > 0) continue;
                if (!stats.Days.TryGetValue(date, out var day)) stats.Days[date] = day = [];
                day[Provider.Antigravity] = day.GetValueOrDefault(Provider.Antigravity) + sample.Tokens;
            }
            stats.Gemini[item.Key] = new(item.Day, item.Revision, replies);
            changed = true;
        }
        if (changed)
            foreach (var key in stats.Gemini.Where(pair => string.CompareOrdinal(pair.Value.Day, oldest) < 0).Select(pair => pair.Key).ToList())
                stats.Gemini.Remove(key);
        return changed;
    }

    private static (string Id, DateTimeOffset? At, Tokens Tokens)? Reply(JsonObject model, string owner)
    {
        var meta = Obj(model["customMetadata"]);
        if (Str(meta?["cascade_id"]) is { } source && source != owner) return null;
        var name = Str(model["modelDisplayName"]) ?? Str(model["responseModel"]);
        if (name?.StartsWith("Gemini", StringComparison.OrdinalIgnoreCase) != true || Obj(model["usage"]) is not { } usage) return null;
        var id = Str(usage["responseId"]) ?? Str(usage["messageId"]) ?? Str(meta?["request_id"]);
        if (string.IsNullOrEmpty(id)) return null;
        long Count(string field) => Num(usage[field]) is > 0 and <= 1_000_000_000 and var value ? (long)value : 0;
        // Input excludes cache reads. Output already includes thinking.
        var tokens = new Tokens(Count("inputTokens") + Count("outputTokens") + Count("cacheWriteTokens"), Count("cacheReadTokens"));
        return tokens.All > 0 ? (Digest(id), IsoDate(Obj(model["chatStartMetadata"])?["createdAt"]), tokens) : null;
    }
}
