import Foundation

/// Only explicitly supported clients may receive a selected account.
enum TerminalAgent {
    static let commands = ["claude", "codex", "agent", "cursor-agent", "copilot", "agy", "opencode"]
    static let providers: [Provider] = [.claude, .codex, .cursor, .copilot, .antigravity, .openCodeGo, .kimi, .glm]
    static let models: [String: Provider] = ["opencode-go": .openCodeGo, "kimi-code-plan-cn": .kimi,
                                             "kimi-for-coding": .kimi, "zai-coding-plan": .glm, "zhipuai-coding-plan": .glm]

    static func service(_ args: [String]) -> String? {
        guard args.count == 2, ["-m", "--model"].contains(args[0]) else { return nil }
        let parts = args[1].components(separatedBy: "/")
        guard parts.count == 2, !parts[1].isEmpty, models[parts[0]] != nil else { return nil }
        return parts[0]
    }

    static func provider(_ command: String, _ args: [String]) -> Provider? {
        switch command {
        case "claude": .claude
        case "codex": .codex
        case "agent", "cursor-agent": .cursor
        case "agy": .antigravity
        case "copilot": .copilot
        case "opencode": service(args).flatMap { models[$0] }
        default: nil
        }
    }

    static func eligible(_ provider: Provider, _ args: [String], _ env: [String: String]) -> Bool {
        guard env["QUOTAKITE_SESSION"] == nil else { return false }
        let overrides: [String]
        switch provider {
        case .claude:
            overrides = ["CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN",
                         "ANTHROPIC_BASE_URL", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"]
        case .codex: overrides = ["CODEX_HOME", "CODEX_API_KEY", "OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN"]
        case .cursor:
            overrides = ["CURSOR_API_KEY", "CURSOR_AUTH_TOKEN", "CURSOR_API_ENDPOINT", "CURSOR_API_URL", "CURSOR_CONFIG_DIR",
                         "GROK_BUILD_AUTH_TOKEN", "GROK_BUILD_API_KEY", "GROK_BUILD_API_ENDPOINT"]
        case .copilot:
            overrides = ["COPILOT_HOME", "COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "GH_HOST", "GH_CONFIG_DIR",
                         "COPILOT_PROVIDER_BASE_URL", "COPILOT_PROVIDERS_CONFIG", "COPILOT_PROVIDER_API_KEY", "COPILOT_API_URL",
                         "COPILOT_PROVIDER_BEARER_TOKEN", "COPILOT_PROVIDER_API_KEY_COMMAND", "COPILOT_OFFLINE"]
        case .antigravity: overrides = ["AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS"]
        case .kimi, .glm, .openCodeGo:
            guard let id = service(args), models[id] == provider else { return false }
            overrides = ["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR", "OPENCODE_AUTH_CONTENT",
                         "OPENCODE_API_KEY", "OPENCODE_GO_API_KEY", "KIMI_API_KEY", "ZHIPU_API_KEY", "ZAI_API_KEY"]
        default: return false
        }
        guard !overrides.contains(where: { env[$0]?.isEmpty == false }) else { return false }
        return provider.usesOpenCode || args.isEmpty || ([.claude, .codex, .cursor].contains(provider) &&
            args.count == 1 && args[0].contains(" ") && !args[0].hasPrefix("-"))
    }
}

extension Provider {
    var usesOpenCode: Bool { self == .kimi || self == .glm || self == .openCodeGo }
    var usesHome: Bool { self == .claude || self == .codex || self == .antigravity }
}

extension Account {
    var isTerminalAccount: Bool {
        guard !isDesktop, TerminalAgent.providers.contains(provider) else { return false }
        if provider.usesOpenCode { return KeyStore.owns(self) && (provider != .glm || terminalService != nil) }
        return provider.usesHome || home == nil
    }

    var terminalService: String? {
        switch provider {
        case .glm:
            return ["api.z.ai": "zai-coding-plan", "open.bigmodel.cn": "zhipuai-coding-plan"][KeyStore.host(self) ?? ""]
        case .kimi: return "kimi-code-plan-cn"
        case .openCodeGo: return "opencode-go"
        default: return nil
        }
    }

    func canContinue(to other: Account) -> Bool {
        isTerminalAccount && other.isTerminalAccount && provider == other.provider && key != other.key &&
            (provider.usesHome ? home != other.home : terminalService == other.terminalService)
    }
}
