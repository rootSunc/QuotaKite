using QuotaKite;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

static class ProviderReplay
{
    static double Seconds(DateTimeOffset t) => (t - DateTimeOffset.UnixEpoch).TotalSeconds;

    public static void Run(string root, DateTimeOffset now)
    {
        var fixtures = JsonNode.Parse(File.ReadAllBytes(Path.Combine(root, "providers.json")))!.AsArray();
        var results = fixtures.Select(item =>
        {
            var v = item!["value"] as JsonObject ?? [];
            var text = item["value"]?.ToString() ?? "";
            var r = item["source"]!.ToString() switch
            {
                "claude" => ClaudeSource.ParseLive(Encoding.UTF8.GetBytes(text), now),
                "cache" => ClaudeSource.ParseCache(v, item["account"]!.ToString()),
                "tail" => CodexSource.LastReading(text),
                "codex" => CodexSource.ParseLimits(v, now),
                "cursor" => CursorSource.ParseUsage(v["period"] as JsonObject, v["summary"] as JsonObject, now),
                "antigravity" => AntigravitySource.ParseUsage(v, now),
                "copilot" => CopilotSource.ParseUsage(v, now),
                "windsurf" => WindsurfSource.ParsePlan(v, now),
                "kiro" => KiroSource.ParseUsage(v, now),
                "amp" => AmpSource.ParseUsage(text, now),
                "grok" => GrokSource.ParseBilling(v, now),
                "command" => GrokSource.ParseCommand(v, now),
                "kimi" => KimiSource.ParseUsage(v, now),
                "workBuddy" => WorkBuddySource.ParseUsage(v, now),
                "glm" => GLMSource.ParseUsage(v, now),
                "openCodeGo" => OpenCodeGoSource.ParseUsage(v, now),
                _ => throw new InvalidDataException("Unknown source"),
            };
            return r == null ? null : new object?[] { r.Plan, Seconds(r.At), r.Windows.Select(w => new object?[] {
                JsonNamingPolicy.CamelCase.ConvertName(w.Kind.ToString()), w.Group, w.Used,
                w.ResetsAt is { } date ? Seconds(date) : null, w.Credits
            }) };
        });
        Console.Write(JsonSerializer.Serialize(results));
    }
}
