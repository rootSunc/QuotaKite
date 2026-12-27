namespace QuotaKite;

public enum TagKind { Ending, Idle, Problem, High }
public sealed record Tag(TagKind Kind, string Text);

/// Headline and tags for a collapsed provider row.
public sealed class Summary
{
    /// Prefer the tightest window among accounts shown in the tray.
    public (Window Window, double Used)? Headline { get; }
    public List<Tag> Tags { get; } = [];

    public Summary(IReadOnlyList<Row> rows, DateTimeOffset now)
    {
        (Window, double)? Highest(IEnumerable<Row> list) =>
            list.SelectMany(row => row.Windows).Where(w => w.Used != null).Select(w => ((Window, double)?)(w, w.Current(now)!.Value)).MaxBy(x => x!.Value.Item2);
        Headline = Highest(rows.Where(row => row.InTray)) ?? Highest(rows);
        var windows = rows.SelectMany(row => row.Windows).ToList();

        var high = windows.Where(w => w.IsHigh(now) && !ReferenceEquals(w, Headline?.Window)).ToList();
        if (high.Count > 0) Tags.Add(new(TagKind.High, high.Count == 1 ? $"{high[0].Label} {Format.Round(high[0].Used!.Value)}%" : L($"{high.Count} low", $"{high.Count} 项快用完")));
        var ending = windows.Where(w => w.IsEnding(now)).OrderBy(w => w.ResetsAt).ToList();
        if (ending.Count > 0)
        {
            var left = Format.Countdown(ending[0].ResetsAt!.Value, now);
            Tags.Add(new(TagKind.Ending, ending.Count == 1 ? L($"{ending[0].Label}: {left} left", $"{ending[0].Label} 剩 {left}") : L($"{ending.Count} reset soon, first {left}", $"{ending.Count} 项快重置，最早 {left}")));
        }
        var idle = windows.Where(w => w.IsIdle(now)).ToList();
        if (idle.Count > 0) Tags.Add(new(TagKind.Idle, idle.Count == 1 ? $"{idle[0].Label} 0%" : L($"{idle.Count} at 0%", $"{idle.Count} 项 0%")));
        if (windows.Any(w => w.IsExpired(now)) || rows.Any(row => row.IsStale)) Tags.Add(new(TagKind.Problem, L("Needs refresh", "待刷新")));
        else if (rows.Any(row => row.Error != null && row.Error != Failure.TokensOnly)) Tags.Add(new(TagKind.Problem, L("Check failed", "查询失败")));
    }
}

/// One tray icon bar per provider.
public sealed record TrayStatus(IReadOnlyList<(Provider Provider, int Used)> Bars, string? Update)
{
    public static TrayStatus From(IReadOnlyList<Row> rows, string? update, DateTimeOffset now) => new(
        ProviderInfo.All.Select(provider => (provider, used: rows.Where(row => row.InTray && row.Account.Provider == provider).SelectMany(row => row.Windows).Max(w => w.Current(now))))
            .Where(x => x.used != null).Select(x => (x.provider, Format.Round(x.used!.Value))).ToList(), update);

    /// The 16-pixel icon fits four bars. Keep the highest values in provider order.
    public IReadOnlyList<(Provider Provider, int Used)> Visible => Bars.OrderByDescending(bar => bar.Used).Take(4).OrderBy(bar => bar.Provider).ToList();

    /// List the highest usage first within the 127-character tooltip limit.
    public string Tooltip
    {
        get
        {
            var lines = new List<string>();
            if (Update != null) lines.Add(L($"QuotaKite {Update} is available", $"QuotaKite {Update} 可以更新"));
            if (Bars.Count == 0) lines.Add(L("QuotaKite: no data yet", "QuotaKite：暂无数据"));
            foreach (var bar in Bars.OrderByDescending(bar => bar.Used)) lines.Add($"{bar.Provider.Name()} {bar.Used}%");
            var text = "";
            foreach (var line in lines)
            {
                if (text.Length + line.Length + 1 > 127) break;
                text += (text == "" ? "" : "\n") + line;
            }
            return text;
        }
    }

    public bool Equals(TrayStatus? other) => other != null && Update == other.Update && Bars.SequenceEqual(other.Bars);
    public override int GetHashCode() => Bars.Count;
}
