namespace QuotaKite;

/// Only explicitly supported clients may receive a selected account.
public static class TerminalAgent
{
    public static readonly string[] Commands = ["claude", "codex", "agent", "cursor-agent", "copilot", "agy", "opencode"];
    public static readonly Provider[] Providers = [Provider.Claude, Provider.Codex, Provider.Cursor, Provider.Copilot,
        Provider.Antigravity, Provider.OpenCodeGo, Provider.Kimi, Provider.GLM];

    public static bool UsesHome(this Provider provider) => provider is Provider.Claude or Provider.Codex or Provider.Antigravity;
    public static bool UsesOpenCode(this Provider provider) => provider is Provider.Kimi or Provider.GLM or Provider.OpenCodeGo;

    public static string? Service(string[] args) =>
        args is ["-m" or "--model", var model] && model.Split('/') is [var service, { Length: > 0 }] ? service : null;

    public static Provider? Resolve(string command, string[] args) => command switch
    {
        "claude" => Provider.Claude,
        "codex" => Provider.Codex,
        "agent" or "cursor-agent" => Provider.Cursor,
        "agy" => Provider.Antigravity,
        "copilot" => Provider.Copilot,
        "opencode" => Service(args) switch
        {
            "opencode-go" => Provider.OpenCodeGo,
            "kimi-code-plan-cn" or "kimi-for-coding" => Provider.Kimi,
            "zai-coding-plan" or "zhipuai-coding-plan" => Provider.GLM,
            _ => null
        },
        _ => null
    };

    public static bool Eligible(Provider provider, string[] args, Func<string, string?> variable)
    {
        if (variable("QUOTAKITE_SESSION") != null || !Providers.Contains(provider)) return false;
        string[] overrides = provider switch
        {
            Provider.Claude => ["CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN",
                "ANTHROPIC_BASE_URL", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"],
            Provider.Codex => ["CODEX_HOME", "CODEX_API_KEY", "OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN"],
            Provider.Cursor => ["CURSOR_API_KEY", "CURSOR_AUTH_TOKEN", "CURSOR_API_ENDPOINT", "CURSOR_API_URL", "CURSOR_CONFIG_DIR",
                "GROK_BUILD_AUTH_TOKEN", "GROK_BUILD_API_KEY", "GROK_BUILD_API_ENDPOINT"],
            Provider.Copilot => ["COPILOT_HOME", "COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "GH_HOST", "GH_CONFIG_DIR",
                "COPILOT_PROVIDER_BASE_URL", "COPILOT_PROVIDERS_CONFIG", "COPILOT_PROVIDER_API_KEY", "COPILOT_API_URL",
                "COPILOT_PROVIDER_BEARER_TOKEN", "COPILOT_PROVIDER_API_KEY_COMMAND", "COPILOT_OFFLINE"],
            Provider.Antigravity => ["AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS"],
            _ => ["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR", "OPENCODE_AUTH_CONTENT",
                "OPENCODE_API_KEY", "OPENCODE_GO_API_KEY", "KIMI_API_KEY", "ZHIPU_API_KEY", "ZAI_API_KEY"]
        };
        if (overrides.Any(key => !string.IsNullOrEmpty(variable(key)))) return false;
        if (provider.UsesOpenCode()) return Resolve("opencode", args) == provider;
        return args.Length == 0 || provider is Provider.Claude or Provider.Codex or Provider.Cursor &&
            args.Length == 1 && args[0].Contains(' ') && !args[0].StartsWith('-');
    }

    public static string? TerminalService(this Account account) => account.Provider switch
    {
        Provider.GLM => KeyStore.Host(account) switch
        {
            "api.z.ai" => "zai-coding-plan",
            "open.bigmodel.cn" => "zhipuai-coding-plan",
            _ => null
        },
        Provider.Kimi => "kimi-code-plan-cn",
        Provider.OpenCodeGo => "opencode-go",
        _ => null
    };

    public static bool Matches(this Account account, string service) =>
        account.TerminalService() == service || account.Provider == Provider.Kimi && service == "kimi-for-coding";

    public static bool CanContinue(this Account current, Account other) =>
        current.IsTerminalAccount && other.IsTerminalAccount && current.Provider == other.Provider && current.Key != other.Key &&
        (current.Provider.UsesHome() ? current.Home != other.Home : current.TerminalService() == other.TerminalService());
}
