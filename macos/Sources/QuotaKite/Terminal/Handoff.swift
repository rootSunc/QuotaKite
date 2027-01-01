import Foundation

/// A launch has its own chain of accounts. Never change the CLI's default sign-in.
struct Handoff {
    struct Checkpoint: Codable, Equatable {
        let id: String
        let path: String
        var explicitLimit = false
        var model: String?

        func valid(for account: Account) -> Bool {
            switch account.provider {
            case .cursor, .copilot: return path.isEmpty && UUID(uuidString: id) != nil
            case .antigravity: return Handoff.validTranscript(self, home: account.home ?? Paths.home)
            case .kimi, .glm, .openCodeGo: return path.isEmpty && Handoff.openCodeID(id)
            case .claude, .codex: break
            default: return false
            }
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
        L("Check the current state and tool results first. Continue unfinished work on the current task. If complete, summarize and wait. Do not repeat completed actions. Ask if the outcome of an irreversible action is unclear.",
          "先核对当前状态和工具结果，继续当前任务中未完成的部分。若已完成，请总结并等待。不要重复已完成的操作。若无法确认不可逆操作的结果，请先询问。")
    }

    static func eligible(_ provider: Provider, arguments: [String], environment env: [String: String]) -> Bool {
        TerminalAgent.eligible(provider, arguments, env)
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

    struct Launch: Equatable {
        var account: Account?
        var managed = false
    }

    /// Resolve the saved identity against today's sign-ins. A missing selection must not
    /// send the user's next prompt to a different account.
    static func launch(_ provider: Provider, _ settings: Settings, discover: (Settings) -> [Account]) -> Launch? {
        let manual = settings.terminalDefaults?[provider.rawValue] != nil
        let selected = settings.terminalAccounts?.filter { $0.hasPrefix(provider.rawValue + ":") }
        guard manual || (selected?.count ?? 0) >= 2 else { return Launch() }
        let group = discover(settings).filter { $0.provider == provider && $0.isTerminalAccount }
        guard let start = group.first(where: settings.isActive) else { return manual ? nil : Launch() }
        let approved = shared(settings) { _ in group }
        let managed = approved.contains(start) && approved.contains(where: start.canContinue)
        return Launch(account: manual || managed || provider == .claude || provider == .codex ? start : nil, managed: managed)
    }

    static func accounts(_ provider: Provider, _ settings: Settings) -> [Account] {
        guard settings.switching(provider).enabled else { return [] }
        return accounts(settings, discover: sources[provider]!.discover)
    }

    static func accounts(_ settings: Settings, discover: (Settings) -> [Account]) -> [Account] {
        shared(settings, discover: discover).filter { settings.switching($0.provider).enabled }
    }

    /// Manual continuation uses the same approval list, even when automatic recovery is off.
    static func shared(_ settings: Settings, discover: (Settings) -> [Account]) -> [Account] {
        guard let allowed = settings.terminalAccounts, allowed.count >= 2 else { return [] }
        return discover(settings).filter { allowed.contains($0.key) && $0.isTerminalAccount }
    }

    static func manualTarget(_ key: String, from current: Account, approved: [Account]) -> Account? {
        guard current.isTerminalAccount, approved.contains(current) else { return nil }
        return approved.first { $0.key == key && current.canContinue(to: $0) }
    }

    static func usage(_ reading: Reading?, now: Date, provider: Provider? = nil, model: String? = nil) -> Double? {
        guard let reading, (0...900).contains(now.timeIntervalSince(reading.at)) else { return nil }
        var windows = reading.windows.filter { !$0.isExpired(now) }
        if provider == .antigravity {
            guard let group = AntigravitySource.group(for: model) else { return nil }
            windows = windows.filter { $0.group == group }
        } else if provider == .glm {
            windows.removeAll { $0.group == "MCP" }
        } else if provider == .copilot, windows.count == 1, windows[0].kind == .monthly, windows[0].used == nil {
            // Copilot's parser returns a nil percentage only for an unlimited plan.
            return 0
        }
        return windows.compactMap(\.used).filter { (0...100).contains($0) }.max()
    }

    static func next(from current: Account, accounts: [Account], visited: Set<String>, explicitLimit: Bool, rule: SwitchingRule = SwitchingRule(),
                     usage: (Account) -> Double?) -> Account? {
        guard current.isTerminalAccount, accounts.contains(current),
              explicitLimit || usage(current) == 100 else { return nil }
        var best: (account: Account, used: Double)?
        for account in rule.ordered(accounts) {
            guard current.canContinue(to: account), !visited.contains(account.key),
                  let used = usage(account), (0..<100).contains(used) else { continue }
            if rule.custom { return account }
            if used < (best?.used ?? 100) { best = (account, used) }
        }
        return best?.account
    }

    static func destination(_ current: Account, _ point: Checkpoint, _ visited: Set<String>) -> Account? {
        let settings = Settings.load()
        let rule = settings.switching(current.provider)
        guard rule.enabled, point.valid(for: current) else { return nil }
        let source = sources[current.provider]!, approved = accounts(current.provider, settings), cache = Cache.load()
        func quota(_ reading: Reading?) -> Double? {
            usage(reading, now: Date(), provider: current.provider, model: point.model)
        }
        return next(from: current, accounts: approved, visited: visited, explicitLimit: point.explicitLimit, rule: rule) { account in
            // A generic stop error needs a live quota check, even if a cached window was full.
            if account != current || account.provider == .claude || account.provider == .codex {
                let local = source.local(account, settings, changed: nil)
                let latest = [cache[account.key], local].compactMap { $0 }.max { $0.at < $1.at }
                if let value = quota(latest), account != current || value == 100 { return value }
            }
            if case .ok(let reading) = source.remote(account) { return quota(reading) }
            return nil
        }
    }
}
