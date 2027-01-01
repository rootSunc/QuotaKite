import Foundation

extension TerminalAgent {
    /// Resolve credentials at launch. Never change a global sign-in or put a secret in argv.
    static func environment(_ account: Account, args: [String], managed: Bool) -> [String: String]? {
        switch account.provider {
        case .claude: return account.home.map { ["CLAUDE_CONFIG_DIR": $0] } ?? [:]
        case .codex: return account.home.map { ["CODEX_HOME": $0] } ?? [:]
        case .antigravity: return AntigravitySource.environment(account.home)
        case .copilot:
            guard let gh = Tool.find("gh"), let token = CopilotSource.token(account, gh: gh) else { return nil }
            return ["COPILOT_GITHUB_TOKEN": token]
        case .cursor:
            guard let token = CursorSource.terminalToken(account) else { return nil }
            return ["CURSOR_AUTH_TOKEN": token]
        case .kimi, .glm, .openCodeGo:
            guard let key = KeyStore.read(account), KeyStore.id(key, host: KeyStore.host(account)) == account.id,
                  let id = service(args), matches(account, id) else { return nil }
            // Go chooses its own endpoint per model. The other plans have one endpoint per service.
            var options = ["apiKey": "{env:QUOTAKITE_OPEN_CODE_KEY}"]
            options["baseURL"] = ["zai-coding-plan": "https://api.z.ai/api/coding/paas/v4",
                                  "zhipuai-coding-plan": "https://open.bigmodel.cn/api/coding/paas/v4",
                                  "kimi-code-plan-cn": "https://api.kimi.com/coding/v1",
                                  "kimi-for-coding": "https://api.kimi.com/coding/v1"][id]
            var config: JSON = ["provider": [id: ["options": options]]]
            var env = ["QUOTAKITE_OPEN_CODE_KEY": key]
            if managed {
                #if QUOTAKITE_APP
                let bundle = Bundle.main
                #else
                let bundle = Bundle.module
                #endif
                guard let plugin = bundle.url(forResource: "opencode-switch", withExtension: "mjs"),
                      let binary = Bundle.main.executablePath else { return nil }
                config["plugin"] = [plugin.absoluteString]
                env["QUOTAKITE_HOOK"] = binary
                env["QUOTAKITE_SERVICE"] = id
            }
            guard let data = try? JSONSerialization.data(withJSONObject: config) else { return nil }
            env["OPENCODE_CONFIG_CONTENT"] = String(decoding: data, as: UTF8.self)
            return env
        default: return nil
        }
    }

    static func matches(_ account: Account, _ service: String) -> Bool {
        account.terminalService == service || (account.provider == .kimi && service == "kimi-for-coding")
    }

    static func arguments(_ provider: Provider, folder: URL, from: Handoff.Checkpoint?, cursorConnected: Bool = false) -> [String]? {
        if provider.usesOpenCode { return from.map { ["--session", $0.id] } ?? [] }
        if provider == .cursor && cursorConnected { return from.map { ["--resume", $0.id, Handoff.prompt] } ?? [] }
        guard let binary = Bundle.main.executablePath else { return nil }
        let hook = AccountSetup.quote(binary) + " --quota-hook "
        func save(_ object: JSON, _ name: String) -> Bool {
            guard let data = try? JSONSerialization.data(withJSONObject: object) else { return false }
            let file = folder.appendingPathComponent(name).path
            writePrivate(data, to: file)
            return FileManager.default.fileExists(atPath: file)
        }
        if provider == .antigravity {
            let line: JSON = ["type": "command", "command": hook + "agy", "stack_with_default": true]
            guard save(["statusLine": line], "settings.json") else { return nil }
            var args = ["--settings", folder.appendingPathComponent("settings.json").path]
            if let from {
                if let model = from.model, AntigravitySource.group(for: model) != nil { args += ["--model", model] }
                let read = L("Read the previous conversation transcript at \(from.path) for context. ",
                             "请先读取上一段对话记录 \(from.path) 了解上下文。")
                args += ["--prompt-interactive", read + Handoff.prompt]
            }
            return args
        }

        let cursor = provider == .cursor
        let events = cursor ? CursorHooks.events :
            ["sessionStart", "userPromptSubmitted", "errorOccurred", "agentStop", "sessionEnd"]
        var hooks: JSON = [:]
        for event in events {
            hooks[event] = cursor ? [["command": hook + event]] : [["type": "command", "bash": hook + event]]
        }
        let manifest = cursor ? ".cursor-plugin/plugin.json" : "plugin.json"
        guard save(["name": "quotakite-switch", "version": "1.0.0", "hooks": "./hooks/hooks.json"], manifest),
              save(["version": 1, "hooks": hooks], "hooks/hooks.json") else { return nil }
        var args = ["--plugin-dir", folder.path]
        if let from {
            args += cursor ? ["--resume", from.id, Handoff.prompt] : ["--resume=" + from.id, "-i", Handoff.prompt]
        }
        return args
    }
}
