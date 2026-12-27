namespace QuotaKite;

/// Use the official CLI to manage the bundled Claude Code plugin.
internal static class ClaudePlugin
{
    public static bool IsInstalled => Json.Obj(Files.ReadJson(Paths.InHome(".claude", "plugins", "installed_plugins.json"))?["plugins"])?["quotakite@quotakite"] != null;

    public static string? Install() => Run("plugin", "install", "quotakite", "--marketplace", Path.Combine(AppContext.BaseDirectory, "claude-plugin"), "--scope", "user");
    public static string? Uninstall() => Run("plugin", "uninstall", "quotakite@quotakite") ?? Run("plugin", "marketplace", "remove", "quotakite");

    private static string? Run(params string[] arguments)
    {
        if (Tool.Find("claude") is not { } claude) return L("The claude command wasn't found.", "没有找到 claude 命令。");
        if (Tool.Run(claude, arguments, TimeSpan.FromSeconds(60)) is not { } result) return L("Couldn't run claude.", "无法运行 claude。");
        return result.Status == 0 ? null : result.Text is { Length: > 0 } text ? text[^Math.Min(400, text.Length)..] : L($"claude returned error {result.Status}.", $"claude 返回错误 {result.Status}。");
    }
}
