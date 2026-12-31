import Foundation

/// A launch has its own chain of accounts. Never change the CLI's default sign-in.
struct Handoff {
    struct Checkpoint: Codable, Equatable {
        let id: String
        let path: String
        var explicitLimit = false

        func valid(for account: Account) -> Bool {
            let claude = account.provider == .claude
            let root = account.home ?? Paths.home + (claude ? "/.claude" : "/.codex")
            let folder = root + (claude ? "/projects" : "/sessions")
            let file = resolved(path)
            guard UUID(uuidString: id) != nil, path.hasPrefix("/"), file.hasPrefix(resolved(folder) + "/"),
                  resolved(folder).hasPrefix(resolved(root) + "/"),
                  (try? URL(fileURLWithPath: file).resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true else { return false }
            return file.hasSuffix((claude ? "/" : "-") + id + ".jsonl")
        }
    }

    static var prompt: String {
        L("Continue the interrupted task. Check the current state and tool results first. Do not repeat completed actions. Ask if the outcome of an irreversible action is unclear.",
          "继续中断的任务。先核对当前状态和工具结果，不要重复已完成的操作。若无法确认不可逆操作的结果，请先询问。")
    }

    static func eligible(_ provider: Provider, arguments: [String], environment env: [String: String]) -> Bool {
        let overrides = provider == .claude
            ? ["CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_BASE_URL",
               "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"]
            : ["CODEX_HOME", "CODEX_API_KEY", "OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN"]
        guard [.claude, .codex].contains(provider), env["QUOTAKITE_SESSION"] == nil,
              !overrides.contains(where: { env[$0]?.isEmpty == false }) else { return false }
        // Subcommands, configuration flags and scripted use must retain their original semantics.
        return arguments.isEmpty || (arguments.count == 1 && arguments[0].contains(" ") && !arguments[0].hasPrefix("-"))
    }

    static func claudeFailure(_ event: JSON, cwd: String) -> Checkpoint? {
        guard event["hook_event_name"] as? String == "StopFailure", event["error"] as? String == "rate_limit",
              let dir = event["cwd"] as? String, resolved(dir) == resolved(cwd),
              let id = event["session_id"] as? String, let path = event["transcript_path"] as? String else { return nil }
        let message = ["error_details", "last_assistant_message"].compactMap { event[$0] as? String }.joined(separator: " ").lowercased()
        let explicit = ["usage limit reached", "hit your limit", "hit your usage limit", "hit your session limit", "weekly limit reached", "session limit reached"].contains { message.contains($0) }
        return Checkpoint(id: id, path: path, explicitLimit: explicit)
    }

    static func codexFailure(_ event: JSON, thread: String) -> Bool {
        guard event["method"] as? String == "turn/completed", let params = event["params"] as? JSON,
              params["threadId"] as? String == thread, let turn = params["turn"] as? JSON,
              turn["status"] as? String == "failed", let error = turn["error"] as? JSON else { return false }
        return error["codexErrorInfo"] as? String == "usageLimitExceeded"
    }

    static func accounts(_ provider: Provider, _ settings: Settings) -> [Account] {
        let allowed = settings.terminalAccounts ?? []
        guard allowed.count >= 2 else { return [] }
        return sources[provider]!.discover(settings).filter { allowed.contains($0.key) && !$0.isDesktop }
    }

    static func usage(_ reading: Reading?, now: Date) -> Double? {
        guard let reading, (0...900).contains(now.timeIntervalSince(reading.at)) else { return nil }
        return reading.windows.filter { !$0.isExpired(now) }.compactMap(\.used).filter { (0...100).contains($0) }.max()
    }

    static func next(from current: Account, accounts: [Account], visited: Set<String>, explicitLimit: Bool,
                     usage: (Account) -> Double?) -> Account? {
        guard accounts.contains(where: { $0.key == current.key && $0.home == current.home }),
              explicitLimit || usage(current) == 100 else { return nil }
        return accounts.compactMap { account -> (Account, Double)? in
            guard account.provider == current.provider, account.key != current.key, account.home != current.home,
                  !visited.contains(account.key), let used = usage(account), used < 100 else { return nil }
            return (account, used)
        }.min { $0.1 < $1.1 }?.0
    }

    static func destination(_ current: Account, _ point: Checkpoint, _ visited: Set<String>) -> Account? {
        let settings = Settings.load(), cache = Cache.load(), source = sources[current.provider]!
        let approved = accounts(current.provider, settings)
        guard point.valid(for: current) else { return nil }
        return next(from: current, accounts: approved, visited: visited, explicitLimit: point.explicitLimit) { account in
            let local = source.local(account, settings, changed: nil)
            let latest = [cache[account.key], local].compactMap { $0 }.max { $0.at < $1.at }
            if let value = usage(latest, now: Date()), account != current || value == 100 { return value }
            if case .ok(let reading) = source.remote(account) { return usage(reading, now: Date()) }
            return nil
        }
    }
}
