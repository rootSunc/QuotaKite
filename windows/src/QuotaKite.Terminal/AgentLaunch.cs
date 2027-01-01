using System.Text.Json;

namespace QuotaKite;

internal static class AgentLaunch
{
    // Resolve credentials at launch. Never change a global sign-in or put a secret in argv.
    public static Dictionary<string, string>? Variables(Account account, string[] args, bool managed)
    {
        switch (account.Provider)
        {
            case Provider.Claude: return account.Home == null ? [] : new() { ["CLAUDE_CONFIG_DIR"] = account.Home };
            case Provider.Codex: return account.Home == null ? [] : new() { ["CODEX_HOME"] = account.Home };
            case Provider.Antigravity: return AntigravitySource.Environment(account.Home);
            case Provider.Copilot:
                if (Tool.Find("gh") is not { } gh || CopilotSource.Token(account, gh) is not { } token) return null;
                return new() { ["COPILOT_GITHUB_TOKEN"] = token };
            case Provider.Cursor:
                if (CursorSource.TerminalToken(account) is not { } access) return null;
                return new() { ["CURSOR_AUTH_TOKEN"] = access };
            case Provider.OpenCodeGo:
            case Provider.Kimi:
            case Provider.GLM:
                if (KeyStore.Read(account) is not { } key || KeyStore.Id(key, KeyStore.Host(account)) != account.Id ||
                    TerminalAgent.Service(args) is not { } id || !account.Matches(id)) return null;
                // Go chooses its own endpoint per model. The other plans have one endpoint per service.
                var options = new Dictionary<string, string> { ["apiKey"] = "{env:QUOTAKITE_OPEN_CODE_KEY}" };
                var endpoint = id switch
                {
                    "zai-coding-plan" => "https://api.z.ai/api/coding/paas/v4",
                    "zhipuai-coding-plan" => "https://open.bigmodel.cn/api/coding/paas/v4",
                    "kimi-code-plan-cn" or "kimi-for-coding" => "https://api.kimi.com/coding/v1",
                    _ => null
                };
                if (endpoint != null) options["baseURL"] = endpoint;
                var config = new Dictionary<string, object>
                {
                    ["provider"] = new Dictionary<string, object> { [id] = new { options } }
                };
                var env = new Dictionary<string, string> { ["QUOTAKITE_OPEN_CODE_KEY"] = key };
                if (managed)
                {
                    var plugin = Path.Combine(AppContext.BaseDirectory, "opencode-switch.mjs");
                    if (!File.Exists(plugin) || Environment.ProcessPath is not { } binary) return null;
                    config["plugin"] = new[] { new Uri(plugin).AbsoluteUri };
                    env["QUOTAKITE_HOOK"] = binary;
                    env["QUOTAKITE_SERVICE"] = id;
                }
                env["OPENCODE_CONFIG_CONTENT"] = JsonSerializer.Serialize(config);
                return env;
            default: return null;
        }
    }

    public static string[] Arguments(Provider provider, string folder, Handoff.Checkpoint? from, bool cursorConnected)
    {
        if (provider.UsesOpenCode()) return from == null ? [] : ["--session", from.Id];
        if (provider == Provider.Cursor && cursorConnected) return from == null ? [] : ["--resume", from.Id, Handoff.Prompt];
        var binary = Environment.ProcessPath!;
        void Save(string name, object value)
        {
            var path = Path.Combine(folder, name);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllText(path, JsonSerializer.Serialize(value));
        }
        if (provider == Provider.Antigravity)
        {
            var line = new { type = "command", command = $"\"{binary}\" --quota-hook agy", stack_with_default = true };
            Save("settings.json", new { statusLine = line });
            string[] args = ["--settings", Path.Combine(folder, "settings.json")];
            if (from == null) return args;
            var read = L($"Read the previous conversation transcript at {from.Path} for context. ", $"请先读取上一段对话记录 {from.Path} 了解上下文。");
            if (from.Model is { } model && AntigravitySource.Group(model) != null) args = [.. args, "--model", model];
            return [.. args, "--prompt-interactive", read + Handoff.Prompt];
        }

        var cursor = provider == Provider.Cursor;
        string[] events = cursor ? CursorHooks.Events :
            ["sessionStart", "userPromptSubmitted", "errorOccurred", "agentStop", "sessionEnd"];
        var hooks = new Dictionary<string, object>();
        foreach (var evt in events)
        {
            var bash = $"'{binary.Replace('\\', '/').Replace("'", "'\\''")}' --quota-hook {evt}";
            var powershell = $"& '{binary.Replace("'", "''")}' --quota-hook {evt}";
            hooks[evt] = cursor ? new[] { new { command = OperatingSystem.IsWindows() ? $"\"{binary}\" --quota-hook {evt}" : bash } }
                : new[] { new { type = "command", bash, powershell } };
        }
        Save(cursor ? ".cursor-plugin/plugin.json" : "plugin.json", new { name = "quotakite-switch", version = "1.0.0", hooks = "./hooks/hooks.json" });
        Save("hooks/hooks.json", new { version = 1, hooks });
        if (from == null) return ["--plugin-dir", folder];
        return cursor ? ["--plugin-dir", folder, "--resume", from.Id, Handoff.Prompt]
            : ["--plugin-dir", folder, "--resume=" + from.Id, "-i", Handoff.Prompt];
    }
}
