namespace QuotaKite;

/// Use the official CLI to manage the bundled Claude Code plugin.
internal static class ClaudePlugin
{
    private static System.Text.Json.Nodes.JsonNode? Installed => Json.Obj(Files.ReadJson(Paths.InHome(".claude", "plugins", "installed_plugins.json"))?["plugins"])?["quotakite@quotakite"];
    public static bool IsInstalled => Installed != null;

    /// Claude Code keeps its own copy of the plugin, so app updates don't reach it by themselves.
    public static void UpdateIfNeeded()
    {
        var manifest = Files.ReadJson(Path.Combine(AppContext.BaseDirectory, "claude-plugin", ".claude-plugin", "plugin.json"));
        if (Json.Str(manifest?["version"]) is { } version && Json.List(Installed).Any(item => Json.Str(item["version"]) != version))
            Run("plugin", "update", "quotakite@quotakite");
    }

    public static string? Install() => Run("plugin", "install", "quotakite", "--marketplace", Path.Combine(AppContext.BaseDirectory, "claude-plugin"), "--scope", "user");
    public static string? Uninstall() => Run("plugin", "uninstall", "quotakite@quotakite") ?? Run("plugin", "marketplace", "remove", "quotakite");

    private static string? Run(params string[] arguments)
    {
        if (Tool.Find("claude") is not { } claude) return L("The claude command wasn't found.", "没有找到 claude 命令。");
        if (Tool.Run(claude, arguments, TimeSpan.FromSeconds(60)) is not { } result) return L("Couldn't run claude.", "无法运行 claude。");
        return result.Status == 0 ? null : result.Text is { Length: > 0 } text ? text[^Math.Min(400, text.Length)..] : L($"claude returned error {result.Status}.", $"claude 返回错误 {result.Status}。");
    }
}
