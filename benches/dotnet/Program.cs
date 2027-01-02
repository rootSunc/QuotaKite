using System.Diagnostics;
using System.Text.Json;
using QuotaKite;

if (args is ["--fixture"]) { Console.ReadLine(); return; }
if (args is ["--poll", var folder])
{
    // Match the timed child wait in QuotaKite.Terminal, using only a mock child.
    var startInfo = new ProcessStartInfo("dotnet") { UseShellExecute = false };
    startInfo.ArgumentList.Add(typeof(QuotaCase).Assembly.Location);
    startInfo.ArgumentList.Add("--fixture");
    using var child = Process.Start(startInfo) ?? throw new InvalidOperationException();
    string? previous = null;
    var checks = 0;
    Console.WriteLine("ready");
    while (!child.WaitForExit(300))
    {
        checks++;
        var path = Path.Combine(folder, "turn");
        if (!File.Exists(path)) continue;
        var turn = File.ReadAllText(path);
        if (turn == previous) continue;
        Console.WriteLine($"turn {turn} {checks}");
        previous = turn;
        checks = 0;
    }
    if (child.ExitCode != 0) throw new InvalidOperationException("Fixture failed");
    return;
}

var root = Path.GetFullPath(args[0]);
var now = new DateTimeOffset(2026, 12, 25, 12, 0, 0, TimeSpan.Zero);
var checkpoint = Path.Combine(root, "checkpoint-dotnet.json");
var mixed = args.Contains("--mixed") || args.Last().StartsWith("tokens-", StringComparison.Ordinal);
string[] folders = ["claude", "codex", "kimi", "kimi-legacy", "workbuddy", "grok"];
Provider[] providers = mixed ? [Provider.Claude, Provider.Codex, Provider.Kimi, Provider.WorkBuddy, Provider.Cursor]
                             : [Provider.Claude, Provider.Codex];
var all = TokenLogs.All.Take(mixed ? 6 : 2).Select((log, index) =>
{
    var folder = Path.Combine(root, folders[index]);
    return log with
    {
        Files = () => log.Provider == Provider.Cursor
            ? [Path.Combine(folder, "daemon.log"), Path.Combine(folder, "daemon.log.1")]
            : Directory.EnumerateFiles(folder, "*.jsonl", SearchOption.AllDirectories).ToList()
    };
}).ToArray();
TokenLog[] one = [all[0] with { Files = () => [Path.Combine(root, "claude", "0", "0.jsonl")] }];
var cases = JsonSerializer.Deserialize<QuotaCase[]>(File.ReadAllText("benches/fixtures/windows.json"))!;
if (args is [_, "--compat", var stage])
{
    if (stage == "terminal") TerminalReplay.Run(root);
    else if (stage == "providers") ProviderReplay.Run(root, now);
    else if (mixed) TokenReplay.Run(stage, root, all, now);
    else Compatibility.Run(stage, root, all, now, cases);
    return;
}
foreach (var sample in cases)
{
    var window = new Window(Kind.Weekly, sample.used, now.AddSeconds(sample.reset));
    var reading = new Reading([window], now.AddSeconds(-sample.age));
    if (window.Current(now) != sample.display || Handoff.Usage(reading, now) != sample.handoff)
        throw new InvalidDataException("Window fixture mismatch");
}
var claude = File.ReadAllBytes(Path.Combine(root, "claude.sample"));
var codex = File.ReadAllBytes(Path.Combine(root, "codex.sample"));
TokenStats stats = new();
while (Console.ReadLine() is { } command)
{
    if (command == "fresh") stats = new();
    var start = Stopwatch.GetTimestamp();
    switch (command)
    {
        case "parse":
            long sum = 0;
            for (int i = 0; i < 10_000; i++) sum += TokenLogs.Claude(claude)!.Tokens.All + TokenLogs.Codex(codex)!.Tokens.All;
            if (sum != 6_230_000) throw new InvalidDataException("Parser mismatch");
            break;
        case "all": case "fresh": stats.Scan(all, now); break;
        case "one": stats.Scan(one, now); break;
        case "save": Files.Save(checkpoint, stats); break;
        case "load": stats = Files.Load<TokenStats>(checkpoint) ?? throw new InvalidDataException(); break;
        default: throw new ArgumentException(command);
    }
    var ns = (long)Stopwatch.GetElapsedTime(start).TotalNanoseconds;
    var days = stats.Days.ToDictionary(day => day.Key, day => providers
        .Select(p => day.Value.GetValueOrDefault(p)).Select(t => new { @new = t.New, cached = t.Cached }));
    Console.WriteLine($"{ns} {stats.Files.Count} {JsonSerializer.Serialize(days)}");
}

record QuotaCase(double age, double reset, double? used, double? display, double? handoff);
