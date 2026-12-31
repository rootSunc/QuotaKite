import Foundation

enum Terminal {
    static func hook() {
        guard let directory = ProcessInfo.processInfo.environment["QUOTAKITE_SESSION"],
              let event = json(FileHandle.standardInput.readDataToEndOfFile()) else { return }
        let path = directory + "/failure"
        if event["hook_event_name"] as? String == "UserPromptSubmit" {
            try? FileManager.default.removeItem(atPath: path)
        } else if let cwd = ProcessInfo.processInfo.environment["QUOTAKITE_CWD"],
                  let point = Handoff.claudeFailure(event, cwd: cwd), let data = try? JSONEncoder().encode(point) {
            writePrivate(data, to: path)
        }
    }

    private static func claudeArguments(_ directory: String, from: Handoff.Checkpoint?) -> [String]? {
        guard let binary = Bundle.main.executablePath else { return nil }
        let command = AccountSetup.quote(binary) + " --quota-hook"
        let hook = ["hooks": [["type": "command", "command": command]]]
        let settings = ["hooks": ["StopFailure": [hook], "UserPromptSubmit": [hook]]]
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

    static func run(_ provider: Provider, _ args: [String]) -> Int32 {
        let own = ProcessInfo.processInfo.environment, name = provider.rawValue
        let paths = (own["PATH"] ?? "").split(separator: ":").filter { $0.hasPrefix("/") }
        guard let tool = paths.map({ $0 + "/" + name }).first(where: FileManager.default.isExecutableFile(atPath:)) else {
            fputs("\(name): " + L("Command not found", "未找到命令") + "\n", stderr)
            return 127
        }
        func original() -> Int32 {
            var argv = vector([tool] + args)
            execv(tool, &argv)
            argv.forEach { free($0) }
            return 126
        }
        var mode = termios()
        guard isatty(0) == 1, isatty(1) == 1, tcgetattr(0, &mode) == 0,
              Handoff.eligible(provider, arguments: args, environment: own) else { return original() }
        let approved = Handoff.accounts(provider, Settings.load())
        guard var current = approved.first(where: { $0.isCurrent }), approved.count > 1 else { return original() }

        guard var session = Session(tool: tool, account: current, args: args) else {
            fputs(L("QuotaKite could not prepare automatic session recovery.\n", "QuotaKite 无法准备自动恢复会话。\n"), stderr)
            return original()
        }
        var visited = Set<String>()
        while true {
            guard let pid = spawn(tool, session.arguments, session.environment) else { return 126 }
            visited.insert(current.key)
            var status: Int32 = 0, handled: Handoff.Checkpoint?
            while true {
                let result = waitpid(pid, &status, WNOHANG)
                if result == pid { return status & 127 == 0 ? status >> 8 : 128 + (status & 127) }
                if result < 0 && errno != EINTR { return 1 }
                Thread.sleep(forTimeInterval: 0.3)
                guard let point = session.checkpoint else { handled = nil; continue }
                if point == handled { continue }
                handled = point
                guard let next = Handoff.destination(current, point, visited) else { continue }
                // A prompt, sign-in or consent can change while checking a backup account.
                func stillWaiting() -> Bool {
                    let allowed = Handoff.accounts(provider, Settings.load())
                    return allowed.contains(current) && allowed.contains(next) && session.checkpoint == point &&
                        point.valid(for: current) && waitpid(pid, &status, WNOHANG) == 0
                }
                guard stillWaiting(), let prepared = Session(tool: tool, account: next, from: point), stillWaiting() else { continue }
                // Signal only our foreground CLI, never other sessions or the shell.
                guard kill(pid, SIGTERM) == 0 else { continue }
                while waitpid(pid, &status, 0) < 0 && errno == EINTR {}
                _ = tcsetattr(0, TCSANOW, &mode)
                fputs("\u{1B}[?1049l\u{1B}[?25h\r\n" + L("QuotaKite · Quota reached. Continuing with another account…\n",
                                                          "QuotaKite · 额度已用完，正在切换账户继续任务…\n"), stderr)
                session = prepared
                current = next
                break
            }
        }
    }

    private final class Session {
        private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("QuotaKite-" + UUID().uuidString)
        private var bridge: CodexTerminal?
        private(set) var environment = ProcessInfo.processInfo.environment
        private(set) var arguments: [String] = []

        init?(tool: String, account: Account, args: [String] = [], from: Handoff.Checkpoint? = nil) {
            do { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700]) }
            catch { return nil }
            environment["QUOTAKITE_SESSION"] = folder.path
            environment["QUOTAKITE_CWD"] = FileManager.default.currentDirectoryPath
            if account.provider == .claude {
                environment["CLAUDE_CONFIG_DIR"] = account.home
                guard let launch = claudeArguments(folder.path, from: from) else { return nil }
                arguments = launch + args
            } else {
                environment["CODEX_HOME"] = account.home
                bridge = CodexTerminal()
                guard let launch = bridge?.start(tool: tool, directory: folder.path, environment: &environment, from: from) else { return nil }
                arguments = launch + args
            }
        }

        var checkpoint: Handoff.Checkpoint? {
            if let bridge { return bridge.checkpoint }
            let marker = folder.path + "/failure"
            guard FileManager.default.fileExists(atPath: marker) else { return nil }
            return FileManager.default.contents(atPath: marker).flatMap { try? JSONDecoder().decode(Handoff.Checkpoint.self, from: $0) }
        }

        deinit {
            bridge?.close()
            try? FileManager.default.removeItem(at: folder)
        }
    }
}
