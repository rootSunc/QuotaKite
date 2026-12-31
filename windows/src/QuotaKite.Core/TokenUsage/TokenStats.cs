using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Serialization;

namespace QuotaKite;

/// Estimated token counts. New includes uncached input, cache writes and output.
/// Cached is context re-read from the cache. Every request reads it again, so it is most of the total
public readonly record struct Tokens(long New, long Cached)
{
    /// The main number in the UI, counted the same way as the vendors' own sites
    [JsonIgnore] public long All => New + Cached;
    public static Tokens operator +(Tokens a, Tokens b) => new(a.New + b.New, a.Cached + b.Cached);
}

/// Save daily usage and log offsets together so a restart never counts the same entries twice.
public sealed class TokenStats
{
    public sealed class Cursor
    {
        public long Offset { get; set; }
        public DateTime Modified { get; set; }
        /// The last entry identifies repeated requests.
        public DateTimeOffset? At { get; set; }
        public string? Key { get; set; }
        public Tokens Tokens { get; set; }
    }

    /// Usage by local date (yyyy-MM-dd) and provider.
    public Dictionary<string, Dictionary<Provider, Tokens>> Days { get; set; } = [];
    public Dictionary<string, GeminiCheckpoint> Gemini { get; set; } = [];
    /// Use a path digest to keep project names out of the saved data.
    public Dictionary<string, Cursor> Files { get; set; } = [];
    private static string Id(string path) => Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(path)))[..16];

    /// Daily usage from Cursor's official records, and when it was last read. Local logs cover only Grok Bot and aren't kept for long
    public Dictionary<string, Tokens> Official { get; set; } = [];
    public DateTimeOffset OfficialAt { get; set; }

    public const int Span = 30;

    /// fetch returns daily usage since a given time, or null on failure. Only the last day already read is read again
    public bool UpdateOfficial(DateTimeOffset now, Func<DateTimeOffset, Dictionary<string, Tokens>?> fetch)
    {
        var oldest = now.ToLocalTime().Date.AddDays(1 - Span);
        var last = OfficialAt == default ? oldest : OfficialAt.ToLocalTime().Date.AddDays(-1);
        var since = last > oldest ? last : oldest;
        if (fetch(new DateTimeOffset(since)) is not { } found) return false;
        foreach (var (day, tokens) in Official)
            if (string.CompareOrdinal(day, Day(oldest)) >= 0 && string.CompareOrdinal(day, Day(since)) < 0) found.TryAdd(day, tokens);
        (Official, OfficialAt) = (found, now);
        return true;
    }

    /// The local date the given number of days before today.
    public static string Day(int back, DateTimeOffset now) => Day(now.ToLocalTime().Date.AddDays(-back));
    public static string Day(DateTime date) => date.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);

    // Queries

    /// Sum the requested days including today. A null provider includes all providers.
    public Tokens Total(Provider? provider, int days, DateTimeOffset now)
    {
        var sum = new Tokens();
        for (var back = 0; back < days; back++)
            if (Days.TryGetValue(Day(back, now), out var day))
                foreach (var (key, tokens) in day) if (provider == null || key == provider) sum += tokens;
        return sum;
    }
    public List<Provider> Providers => ProviderInfo.All.Where(provider => Days.Values.Any(day => day.ContainsKey(provider))).ToList();
    /// Today’s totals include zero for known providers with no activity.
    public Dictionary<Provider, long> Today(DateTimeOffset now) => Providers.ToDictionary(provider => provider, provider => Total(provider, 1, now).All);
    public string? FirstDay(Provider provider) => Days.Where(day => day.Value.ContainsKey(provider)).Min(day => day.Key);
    /// A copy for the UI with only the daily numbers. Each day uses the larger of the local and official totals, so usage in both isn't counted twice
    public TokenStats Snapshot()
    {
        var days = Days.ToDictionary(day => day.Key, day => new Dictionary<Provider, Tokens>(day.Value));
        foreach (var (name, tokens) in Official)
        {
            if (!days.TryGetValue(name, out var day)) days[name] = day = [];
            if (tokens.All > day.GetValueOrDefault(Provider.Cursor).All) day[Provider.Cursor] = tokens;
        }
        return new() { Days = days };
    }

    // Log scanning

    /// Read new entries and report changes.
    public bool Scan(IEnumerable<TokenLog> logs, DateTimeOffset now, CancellationToken cancel = default, Action? progress = null)
    {
        var oldest = new DateTimeOffset(now.ToLocalTime().Date.AddDays(1 - Span));
        var found = new List<(TokenLog Log, FileInfo File)>();
        // Query each file because the directory listing can report stale sizes for open files.
        foreach (var log in logs)
            foreach (var path in log.Files())
                // Offsets follow paths. Read the rotated .1 file only on the first scan to avoid double counting.
                if (!(path.EndsWith(".1", StringComparison.Ordinal) && Files.ContainsKey(Id(path[..^2]))) && new FileInfo(path) is { Exists: true } file && file.LastWriteTimeUtc >= oldest.UtcDateTime && Files.GetValueOrDefault(Id(path))?.Offset != file.Length) found.Add((log, file));

        var changed = false;
        foreach (var (log, file) in found.OrderByDescending(item => item.File.LastWriteTimeUtc))
        {
            if (cancel.IsCancellationRequested) return changed;
            var id = Id(file.FullName);
            var known = Files.TryGetValue(id, out var cursor);
            cursor ??= new();
            // After truncation or rotation, start over and skip the period already counted.
            var counted = file.Length < cursor.Offset ? cursor.At : null;
            if (file.Length < cursor.Offset) cursor.Offset = 0;
            var start = cursor.Offset;
            cursor.Modified = file.LastWriteTimeUtc;
            cursor.Offset = ReadLines(file.FullName, start, log.Marker, line =>
            {
                if (log.Parse(line) is not { } sample || sample.At < oldest || sample.At <= counted) return;
                // Repeated entries for one request have cumulative counts. Add only the increase.
                var previous = sample.Key == cursor.Key ? cursor.Tokens : default;
                var added = new Tokens(Math.Max(0, sample.Tokens.New - previous.New), Math.Max(0, sample.Tokens.Cached - previous.Cached));
                (cursor.At, cursor.Key, cursor.Tokens) = (sample.At, sample.Key, previous + added);
                if (added == default) return;
                var name = Day(sample.At.ToLocalTime().Date);
                if (!Days.TryGetValue(name, out var day)) Days[name] = day = [];
                day[log.Provider] = day.GetValueOrDefault(log.Provider) + added;
            });
            changed |= cursor.Offset != start || !known;
            Files[id] = cursor;
            progress?.Invoke();
        }
        // Drop stale offsets. Rescanning an inactive log skips entries outside the 30-day window.
        if (changed) foreach (var path in Files.Where(item => item.Value.Modified < oldest.UtcDateTime.AddDays(-5)).Select(item => item.Key).ToList()) Files.Remove(path);
        return changed;
    }

    public delegate void LineReader(ReadOnlySpan<byte> line);

    /// Read complete matching lines from the offset and resume after the last newline.
    public static long ReadLines(string path, long offset, string marker, LineReader body, int chunk = 1 << 18, int longest = 8 << 20)
    {
        var mark = Encoding.UTF8.GetBytes(marker);
        var consumed = offset;
        try
        {
            using var file = new FileStream(path, new FileStreamOptions { Mode = FileMode.Open, Access = FileAccess.Read, Share = FileShare.ReadWrite | FileShare.Delete, BufferSize = 0 });
            file.Seek(offset, SeekOrigin.Begin);
            var buffer = new byte[chunk * 2];
            var held = 0;
            var skipping = false;   // Skip the rest of an oversized line.
            while (true)
            {
                if (held + chunk > buffer.Length) Array.Resize(ref buffer, buffer.Length * 2);
                var count = file.Read(buffer, held, chunk);
                if (count == 0) return consumed;
                int end = held + count, line = 0, search = held;
                while (buffer.AsSpan(search, end - search).IndexOf((byte)'\n') is >= 0 and var next)
                {
                    var stop = search + next;
                    var text = buffer.AsSpan(line, stop - line);
                    if (!skipping && text.IndexOf(mark) >= 0) body(text);
                    skipping = false;
                    line = search = stop + 1;
                }
                consumed += line;
                held = end - line;
                if (held > longest || (skipping && line == 0))
                {
                    consumed += held;
                    held = 0;
                    skipping = true;
                }
                else if (line > 0) Buffer.BlockCopy(buffer, line, buffer, 0, held);
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return consumed; }
    }
}
