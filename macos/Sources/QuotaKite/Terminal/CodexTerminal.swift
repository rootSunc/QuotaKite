import Foundation

/// One private app server per terminal. The official TUI remains the only client
/// answering approval requests. Only the selected root thread can trigger a switch.
final class CodexTerminal {
    private let server = Process()
    private let ready = DispatchSemaphore(value: 0)
    private let lock = NSLock()
    private var socket: URLSessionWebSocketTask?
    private var monitor: Task<Void, Never>?
    private var observed: SessionTurn?
    private var started = false
    private var endpoint = ""
    private let secret = UUID().uuidString + UUID().uuidString
    private var fork: String?
    private let cwd = FileManager.default.currentDirectoryPath

    var turn: SessionTurn? { lock.withLock { observed } }

    func close() {
        monitor?.cancel()
        socket?.cancel(with: .goingAway, reason: nil)
        if server.isRunning { server.terminate() }
    }

    func start(tool: String, directory: String, environment: inout [String: String], from: Handoff.Checkpoint?) -> [String]? {
        let key = directory + "/key"
        writePrivate(Data(secret.utf8), to: key)
        defer { try? FileManager.default.removeItem(atPath: key) }
        let stderr = Pipe()
        server.executableURL = URL(fileURLWithPath: tool)
        server.arguments = ["app-server", "--listen", "ws://127.0.0.1:0", "--ws-auth", "capability-token", "--ws-token-file", key]
        server.environment = environment
        server.standardError = stderr
        server.standardInput = FileHandle.nullDevice
        server.standardOutput = FileHandle.nullDevice
        do { try server.run() } catch { return nil }

        let address = DispatchSemaphore(value: 0)
        DispatchQueue.global().async { [self] in
            var lines = ""
            while true {
                let part = stderr.fileHandleForReading.availableData
                if part.isEmpty { address.signal(); return }
                if !lines.isEmpty || endpoint.isEmpty {
                    lines += String(decoding: part, as: UTF8.self)
                    if let match = lines.range(of: #"listening on: ws://127\.0\.0\.1:[0-9]+\r?\n"#, options: .regularExpression) {
                        endpoint = String(lines[match].dropFirst("listening on: ".count)).trimmingCharacters(in: .whitespacesAndNewlines)
                        lines = ""
                        address.signal()
                    } else if lines.count > 16384 { lines = String(lines.suffix(128)) }
                }
            }
        }
        guard address.wait(timeout: .now() + 8) == .success, let url = URL(string: endpoint), url.port != nil else { return nil }
        var request = URLRequest(url: url)
        request.setValue("Bearer " + secret, forHTTPHeaderField: "Authorization")
        let connection = URLSession.shared.webSocketTask(with: request)
        connection.maximumMessageSize = 32 * 1024 * 1024
        socket = connection
        connection.resume()
        monitor = Task.detached { [self] in
            defer { lock.withLock { observed = nil } }
            do { try await observe(connection, from: from) }
            catch { ready.signal() }
        }
        guard ready.wait(timeout: .now() + 15) == .success, started else { return nil }
        environment["QUOTAKITE_SERVER_TOKEN"] = secret
        let args = ["--remote", endpoint, "--remote-auth-token-env", "QUOTAKITE_SERVER_TOKEN"]
        return args + (fork.map { ["resume", $0, Handoff.prompt] } ?? ["-C", cwd])
    }

    private func observe(_ connection: URLSessionWebSocketTask, from: Handoff.Checkpoint?) async throws {
        func send(_ method: String, _ id: Int?, _ params: JSON = [:]) async throws {
            var object: JSON = ["method": method]
            if let id { object["id"] = id; object["params"] = params }
            let data = try JSONSerialization.data(withJSONObject: object)
            try await connection.send(.string(String(decoding: data, as: UTF8.self)))
        }
        try await send("initialize", 1, ["clientInfo": ["name": "quotakite", "version": "1"], "capabilities": ["experimentalApi": true]])
        var root: Handoff.Checkpoint?
        var attached = false
        while !Task.isCancelled {
            guard case .string(let line) = try await connection.receive(), let event = json(Data(line.utf8)) else { continue }
            let id = number(event["id"]), result = event["result"] as? JSON
            let params = event["params"] as? JSON, method = event["method"] as? String
            if id == 1, method == nil {
                guard result != nil else { throw CocoaError(.fileReadUnknown) }
                try await send("initialized", nil)
                if let from {
                    try await send("thread/fork", 2, ["threadId": from.id, "path": from.path, "cwd": cwd, "excludeTurns": true])
                } else { started = true; ready.signal() }
            }
            if method == "thread/started" || (id == 2 && method == nil) {
                let thread = (result ?? params)?["thread"] as? JSON
                let child = thread?["parentThreadId"] is String || (thread?["source"] as? JSON)?["subAgent"] != nil
                if let thread, !child,
                   let tid = thread["id"] as? String, let path = thread["path"] as? String,
                   let dir = thread["cwd"] as? String, resolved(dir) == resolved(cwd) {
                    if id == 2 {
                        guard tid != from?.id, thread["forkedFromId"] as? String == from?.id else { throw CocoaError(.fileReadUnknown) }
                        fork = tid
                        started = true
                        ready.signal()
                    }
                    if root?.id != tid || id == 2 {
                        lock.withLock { observed = nil }
                        root = .init(id: tid, path: path, explicitLimit: true)
                        attached = id == 2
                    }
                } else if id == 2 { throw CocoaError(.fileReadUnknown) }
                else if !child {
                    root = nil
                    lock.withLock { observed = nil }
                }
            }
            if method == "thread/closed", params?["threadId"] as? String == root?.id {
                root = nil
                lock.withLock { observed = nil }
            }
            guard let root else { continue }
            lock.withLock { observed = SessionTurn.codex(event, root: root, previous: observed) }
            if method == "thread/status/changed", params?["threadId"] as? String == root.id,
               (params?["status"] as? JSON)?["type"] as? String == "active" {
                // A new rollout doesn't exist on disk until the first turn starts.
                if !attached {
                    try await send("thread/resume", 3, ["threadId": root.id, "excludeTurns": true])
                    attached = true
                }
            }
            if id == 3, event["error"] != nil { attached = false }
        }
    }
}
