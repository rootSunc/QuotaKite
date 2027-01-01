import Foundation

enum Terminal {
    static func hook(_ name: String?) {
        let env = ProcessInfo.processInfo.environment
        guard let directory = env["QUOTAKITE_SESSION"] else { return }
        var name = name
        if let hook = name, hook.hasPrefix("cursor-") {
            guard env["QUOTAKITE_CURSOR_SESSION"] == directory else { return }
            name = String(hook.dropFirst("cursor-".count))
        }
        guard let event = json(FileHandle.standardInput.readDataToEndOfFile()) else { return }
        let path = directory + "/turn"
        guard let cwd = ProcessInfo.processInfo.environment["QUOTAKITE_CWD"] else { return }
        let previous = readTurn(path)
        // Copilot may issue sessionStart concurrently with the first prompt.
        if name == "sessionStart", let id = event["sessionId"] as? String, previous == nil || previous?.point.id == id { return }
        let state: SessionTurn?
        if let name { state = SessionTurn.agent(name, event: event, cwd: cwd, previous: previous) }
        else { state = SessionTurn.claude(event, cwd: cwd, previous: previous) }
        if let turn = state, let data = try? JSONEncoder().encode(turn) {
            writePrivate(data, to: path)
        } else { try? FileManager.default.removeItem(atPath: path) }
    }

    private static func readTurn(_ path: String) -> SessionTurn? {
        guard FileManager.default.fileExists(atPath: path) else { return nil }
        return FileManager.default.contents(atPath: path).flatMap { try? JSONDecoder().decode(SessionTurn.self, from: $0) }
    }

    private static func claudeArguments(_ directory: String, from: Handoff.Checkpoint?) -> [String]? {
        guard let binary = Bundle.main.executablePath else { return nil }
        let command = AccountSetup.quote(binary) + " --quota-hook"
        let hook = ["hooks": [["type": "command", "command": command]]]
        let events = ["SessionStart", "UserPromptSubmit", "Stop", "StopFailure", "Interrupt"]
        let settings = ["hooks": Dictionary(uniqueKeysWithValues: events.map { ($0, [hook]) })]
        let path = directory + "/hooks.json"
        guard let data = try? JSONSerialization.data(withJSONObject: settings) else { return nil }
        writePrivate(data, to: path)
        return ["--settings", path] + (from.map { ["--resume", $0.path, "--fork-session", Handoff.prompt] } ?? [])
    }

    private static func vector(_ strings: [String]) -> [UnsafeMutablePointer<CChar>?] {
        strings.map { strdup($0) } + [nil]
    }

    // Keep the child in the shell's foreground process group with all three TTY handles.
    private static func spawn(_ tool: String, _ arguments: [String], _ environment: [String: String]) -> pid_t? {
        var argv = vector([tool] + arguments), env = vector(environment.map { $0 + "=" + $1 })
        defer { (argv + env).forEach { free($0) } }
        var pid: pid_t = 0
        return posix_spawn(&pid, tool, nil, nil, &argv, &env) == 0 ? pid : nil
    }

    static func run(_ name: String, _ args: [String]) -> Int32 {
        let own = ProcessInfo.processInfo.environment
        let paths = (own["PATH"] ?? "").split(separator: ":").filter { $0.hasPrefix("/") }
        func executable(_ command: String) -> String? {
            paths.map { $0 + "/" + command }.first(where: FileManager.default.isExecutableFile(atPath:))
        }
        guard let tool = executable(name) else {
            fputs("\(name): " + L("Command not found", "未找到命令") + "\n", stderr)
            return 127
        }
        func original(_ account: Account? = nil) -> Int32 {
            if let account {
                guard let extra = TerminalAgent.environment(account, args: args, managed: false) else {
                    fputs(L("QuotaKite · Selected sign-in unavailable.\n", "QuotaKite · 无法使用所选账户登录。\n"), stderr)
                    return 1
                }
                for (key, value) in extra where setenv(key, value, 1) != 0 { return 126 }
            }
            var argv = vector([tool] + args)
            execv(tool, &argv)
            argv.forEach { free($0) }
            return 126
        }
        var mode = termios()
        guard isatty(0) == 1, isatty(1) == 1, tcgetattr(0, &mode) == 0,
              let provider = TerminalAgent.provider(name, args),
              name != "agent" || executable("cursor-agent").map(resolved) == resolved(tool),
              Handoff.eligible(provider, arguments: args, environment: own) else { return original() }
        guard let launch = Handoff.launch(provider, Settings.load(), discover: sources[provider]!.discover) else {
            fputs(L("QuotaKite · Selected account unavailable. Choose another account in the quota panel.\n",
                    "QuotaKite · 所选账户不可用，请在额度面板中切换账户。\n"), stderr)
            return 1
        }
        if let account = launch.account, let service = TerminalAgent.service(args), !TerminalAgent.matches(account, service) {
            return original()
        }
        guard launch.managed, var current = launch.account else { return original(launch.account) }

        guard var session = Session(tool: tool, account: current, args: args) else {
            fputs(L("QuotaKite could not prepare session switching.\n", "QuotaKite 无法准备会话切换。\n"), stderr)
            return original(current)
        }
        var visited = Set<String>()
        while true {
            guard let pid = spawn(tool, session.arguments, session.environment) else { return 126 }
            visited.insert(current.key)
            let live = LiveSession.Publisher()
            var status: Int32 = 0, handled: SessionTurn?, exited = false
            while true {
                let result = exited ? pid : waitpid(pid, &status, WNOHANG)
                if result == pid { return status & 127 == 0 ? status >> 8 : 128 + (status & 127) }
                if result < 0 && errno != EINTR { return 1 }
                Thread.sleep(forTimeInterval: 0.3)
                let state = session.turn
                live.update(state, account: current)
                guard let turn = state, turn.phase != .working else { continue }
                let point = turn.point, request = live.directory.requested(turn.token)
                // Manual requests remain queued during the client's retry backoff.
                if turn.busy && request != nil { continue }
                var switched = false
                defer {
                    if !switched, let request, live.directory.requested(turn.token) == request {
                        live.directory.cancel(turn.token)
                        fputs(L("QuotaKite · Could not switch. Check the session and approved accounts.\n",
                                "QuotaKite · 未能切换，请检查会话和已授权的账户。\n"), stderr)
                    }
                }
                func approved() -> [Account] {
                    let settings = Settings.load()
                    return request == nil ? Handoff.accounts(provider, settings) : Handoff.shared(settings, discover: sources[provider]!.discover)
                }
                let next: Account
                if let request {
                    guard let target = Handoff.manualTarget(request, from: current, approved: approved()) else { continue }
                    next = target
                } else {
                    guard turn.phase == .limited || turn.phase == .retrying, handled != turn else { continue }
                    handled = turn
                    guard let target = Handoff.destination(current, point, visited) else { continue }
                    next = target
                }
                // A prompt, sign-in, request or consent can change while preparing a fork.
                func stillWaiting() -> Bool {
                    let allowed = approved()
                    if session.turn != turn {
                        // The live quota query outlasted the backoff. Try again on the next pause.
                        if turn.phase == .retrying { handled = nil }
                        return false
                    }
                    guard allowed.contains(current), allowed.contains(next),
                          live.directory.requested(turn.token) == request, point.valid(for: current) else { return false }
                    let result = waitpid(pid, &status, WNOHANG)
                    exited = result == pid
                    return result == 0
                }
                guard stillWaiting() else { continue }
                guard let prepared = Session(tool: tool, account: next, args: provider.usesOpenCode ? args : [], from: point) else {
                    // A cached quota can outlive a sign-in. Only automatic switches may try the next account.
                    if request == nil { visited.insert(next.key); handled = nil }
                    continue
                }
                guard stillWaiting() else { continue }
                // Signal only our foreground CLI, never other sessions or the shell.
                guard kill(pid, SIGTERM) == 0 else { continue }
                while waitpid(pid, &status, 0) < 0 && errno == EINTR {}
                _ = tcsetattr(0, TCSANOW, &mode)
                switched = true
                let message = request == nil
                    ? L("QuotaKite · Quota reached. Continuing with another account…", "QuotaKite · 额度已用完，正在切换账户继续任务…")
                    : L("QuotaKite · Continuing with the selected account…", "QuotaKite · 正在用所选账户继续任务…")
                fputs("\u{1B}[?1049l\u{1B}[?25h\r\n" + message + "\n", stderr)
                session = prepared
                current = next
                break
            }
        }
    }

    private final class Session {
        private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("QuotaKite-" + UUID().uuidString)
        private var bridge: CodexTerminal?
        private var copilot: CopilotFailure?
        private(set) var environment = ProcessInfo.processInfo.environment
        private(set) var arguments: [String] = []

        init?(tool: String, account: Account, args: [String] = [], from: Handoff.Checkpoint? = nil) {
            do { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700]) }
            catch { return nil }
            environment["QUOTAKITE_SESSION"] = folder.path
            environment["QUOTAKITE_CWD"] = FileManager.default.currentDirectoryPath
            guard let extra = TerminalAgent.environment(account, args: args, managed: true) else { return nil }
            environment.merge(extra) { _, value in value }
            if account.provider == .claude {
                guard let launch = claudeArguments(folder.path, from: from) else { return nil }
                arguments = launch + args
            } else if account.provider == .codex {
                bridge = CodexTerminal()
                guard let launch = bridge?.start(tool: tool, directory: folder.path, environment: &environment, from: from) else { return nil }
                arguments = launch + args
            } else {
                if account.provider == .copilot { copilot = CopilotFailure() }
                if account.provider.usesOpenCode, let from {
                    environment["QUOTAKITE_RESUME"] = from.id
                    environment["QUOTAKITE_PROMPT"] = Handoff.prompt
                }
                let connected = account.provider == .cursor && CursorHooks().installed
                if connected { environment["QUOTAKITE_CURSOR_SESSION"] = folder.path }
                guard let launch = TerminalAgent.arguments(account.provider, folder: folder, from: from, cursorConnected: connected) else { return nil }
                arguments = launch + args
            }
        }

        var turn: SessionTurn? {
            if let bridge { return bridge.turn }
            guard let state = Terminal.readTurn(folder.path + "/turn") else { return nil }
            return copilot?.check(state) ?? state
        }

        deinit {
            bridge?.close()
            try? FileManager.default.removeItem(at: folder)
        }
    }
}
