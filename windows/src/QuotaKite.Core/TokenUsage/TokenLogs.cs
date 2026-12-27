using System.Text;

namespace QuotaKite;

/// Adjacent log entries with the same key in one file belong to one request.
public sealed record TokenSample(DateTimeOffset At, string Key, Tokens Tokens);

public delegate TokenSample? TokenParser(ReadOnlySpan<byte> line);
/// A session log format. Only lines containing Marker are parsed.
public sealed record TokenLog(Provider Provider, string Marker, Func<IEnumerable<string>> Files, TokenParser Parse);

/// Log locations and formats for each provider.
public static class TokenLogs
{
    public static IReadOnlyList<TokenLog> All { get; } =
    [
        new(Provider.Claude, "\"usage\":{", () => Json([Paths.InHome(".claude", "projects"), .. Settings.AddedHomes(Provider.Claude).Select(home => Path.Combine(home, "projects"))]), Claude),
        new(Provider.Codex, "\"token_count\"", () => Json([Paths.InHome(".codex", "sessions"), .. Settings.AddedHomes(Provider.Codex).Select(home => Path.Combine(home, "sessions"))]), Codex),
        new(Provider.Kimi, "\"usage.record\"", () => Json([Paths.InHome(".kimi-code", "sessions")]), Kimi),
        new(Provider.Kimi, "\"StatusUpdate\"", () => Json([Paths.InHome(".kimi", "sessions")]), OldKimi),
        new(Provider.WorkBuddy, "\"rawUsage\"", () => Json(new[] { ".workbuddy", ".workbuddy-ai", ".codebuddy" }.Select(name => Paths.InHome(name, "projects"))), Buddy),
        new(Provider.Cursor, "Setting token details", () => new[] { "daemon.log", "daemon.log.1" }.Select(name => Paths.InHome(".grok", "agent-host-daemon", name)), Grok),
    ];

    private static readonly EnumerationOptions Deep = new() { RecurseSubdirectories = true, IgnoreInaccessible = true };
    private static List<string> Json(IEnumerable<string> roots)
    {
        var files = new List<string>();
        foreach (var root in roots.Where(Directory.Exists))
            try { files.AddRange(Directory.EnumerateFiles(root, "*.jsonl", Deep)); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }   // The directory disappeared during enumeration.
        return files;
    }

    private static long Count(JsonNode? node) => Num(node) is > 0 and < 1e15 and var value ? (long)value : 0;

    /// Each content block of a reply repeats the usage figures.
    public static TokenSample? Claude(ReadOnlySpan<byte> line)
    {
        var root = Parse(line);
        var message = Obj(root?["message"]);
        if (Str(root?["type"]) != "assistant" || IsoDate(root!["timestamp"]) is not { } at || Str(message?["id"]) is not { } id || Obj(message!["usage"]) is not { } usage) return null;
        return new(at, id, new(Count(usage["input_tokens"]) + Count(usage["cache_creation_input_tokens"]) + Count(usage["output_tokens"]), Count(usage["cache_read_input_tokens"])));
    }

    /// An unchanged cumulative total identifies a duplicate event.
    public static TokenSample? Codex(ReadOnlySpan<byte> line)
    {
        var root = Parse(line);
        var payload = Obj(root?["payload"]);
        var info = Obj(payload?["info"]);
        if (Str(payload?["type"]) != "token_count" || IsoDate(root!["timestamp"]) is not { } at || Obj(info?["last_token_usage"]) is not { } usage || Obj(info!["total_token_usage"]) is not { } total) return null;
        var cached = Count(usage["cached_input_tokens"]);
        return new(at, Count(total["total_tokens"]).ToString(), new(Math.Max(0, Count(usage["input_tokens"]) - cached) + Count(usage["output_tokens"]), cached));
    }

    /// Kimi Code logs one entry per request. Use the timestamp and counts in place of a request ID.
    public static TokenSample? Kimi(ReadOnlySpan<byte> line)
    {
        var root = Parse(line);
        if (Str(root?["type"]) != "usage.record" || EpochDate(Num(root!["time"]) / 1000) is not { } at || Obj(root["usage"]) is not { } usage) return null;
        var tokens = new Tokens(Count(usage["inputOther"]) + Count(usage["inputCacheCreation"]) + Count(usage["output"]), Count(usage["inputCacheRead"]));
        return new(at, $"{at.ToUnixTimeMilliseconds()}/{tokens.New}/{tokens.Cached}", tokens);
    }

    /// Older kimi-cli versions log subagent usage separately. Ignore the wrapped copy in the main log.
    public static TokenSample? OldKimi(ReadOnlySpan<byte> line)
    {
        var root = Parse(line);
        var message = Obj(root?["message"]);
        var payload = Obj(message?["payload"]);
        if (Str(message?["type"]) != "StatusUpdate" || EpochDate(Num(root!["timestamp"])) is not { } at || Obj(payload?["token_usage"]) is not { } usage) return null;
        return new(at, Str(payload!["message_id"]) ?? at.ToUnixTimeMilliseconds().ToString(), new(Count(usage["input_other"]) + Count(usage["input_cache_creation"]) + Count(usage["output"]), Count(usage["input_cache_read"])));
    }

    /// WorkBuddy and CodeBuddy CLI can log a reply and a tool call for the same step. Input includes cached tokens.
    public static TokenSample? Buddy(ReadOnlySpan<byte> line)
    {
        var root = Parse(line);
        var data = Obj(root?["providerData"]);
        if (EpochDate(Num(root?["timestamp"]) / 1000) is not { } at || Obj(data?["rawUsage"]) is not { } usage) return null;
        var step = Str(data!["messageId"]) is { } id && Num(data["stepSeq"]) is { } number ? $"{id}/{(long)number}" : null;
        var cached = Count(usage["prompt_cache_hit_tokens"]);
        return new(at, step ?? Str(root!["id"]) ?? at.ToUnixTimeMilliseconds().ToString(), new(Math.Max(0, Count(usage["prompt_tokens"]) - cached) + Count(usage["completion_tokens"]), cached));
    }

    /// Grok Bot logs each request on one plain-text line.
    public static TokenSample? Grok(ReadOnlySpan<byte> line)
    {
        var text = Encoding.UTF8.GetString(line);
        long? Value(string name)
        {
            var start = text.LastIndexOf($" {name}: ", StringComparison.Ordinal);
            if (start < 0) return null;
            var digits = text.AsSpan(start + name.Length + 3);
            var end = digits.IndexOfAnyExceptInRange('0', '9');
            return long.TryParse(end < 0 ? digits : digits[..end], out var value) ? value : null;
        }
        // The leading UTC timestamp only needs second precision.
        if (text.Length < 19 || IsoDate(text[..19] + "Z") is not { } at || Value("inputTokens") is not { } input || Value("outputTokens") is not { } output) return null;
        var cached = Value("cacheReadTokens") ?? 0;
        return new(at, $"{input}/{output}/{cached}", new(Math.Max(0, input - cached) + output, cached));
    }
}
