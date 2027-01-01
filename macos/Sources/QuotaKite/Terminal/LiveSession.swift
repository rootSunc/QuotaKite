import Foundation

/// Only the launcher has the transcript path and can restart its own child.
/// The panel addresses a turn by a random token and sends only the destination key.
struct LiveSession: Codable, Equatable {
    let token: UUID
    let provider: Provider
    let source: String
    let project: String
    let pid: Int32
    let busy: Bool

    struct Option: Equatable {
        let session: LiveSession
        let destination: String
        let cancel: Bool

        var title: String {
            if cancel { return L("Cancel", "取消接续") }
            return session.busy ? L("After turn", "本轮后接续") : L("Continue", "接续")
        }

        var label: String { "\(session.project) · PID \(session.pid) · \(title)" }
    }

    struct Directory {
        var root = Paths.support + "/terminal-sessions"

        private func path(_ token: UUID) -> String { root + "/" + token.uuidString }
        private func load(_ file: String) -> LiveSession? {
            guard let data = FileManager.default.contents(atPath: file) else { return nil }
            return try? JSONDecoder().decode(LiveSession.self, from: data)
        }

        func publish(_ session: LiveSession) {
            if let data = try? JSONEncoder().encode(session) { writePrivate(data, to: path(session.token) + ".json") }
        }

        func requested(_ token: UUID) -> String? {
            let file = path(token) + ".request"
            guard FileManager.default.fileExists(atPath: file) else { return nil }
            return try? String(contentsOfFile: file, encoding: .utf8)
        }

        func cancel(_ token: UUID) { try? FileManager.default.removeItem(atPath: path(token) + ".request") }

        func remove(_ token: UUID) {
            try? FileManager.default.removeItem(atPath: path(token) + ".json")
            cancel(token)
        }

        private func sessions() -> [LiveSession] {
            guard let names = try? FileManager.default.contentsOfDirectory(atPath: root) else { return [] }
            var result: [LiveSession] = []
            for name in names.sorted() where name.hasSuffix(".json") {
                guard let session = load(root + "/" + name), name == session.token.uuidString + ".json", session.pid > 0 else { continue }
                if kill(session.pid, 0) != 0 && errno == ESRCH { remove(session.token); continue }
                result.append(session)
            }
            return result
        }

        func cancelRequests(involving key: String) {
            for session in sessions() where session.source == key || requested(session.token) == key {
                cancel(session.token)
            }
        }

        func options(settings: Settings, accounts: [Account]) -> [Option] {
            let allowed = Handoff.shared(settings) { _ in accounts }
            guard allowed.count > 1 else { return [] }
            var options: [Option] = []
            for session in sessions() {
                guard let source = allowed.first(where: { $0.key == session.source && $0.provider == session.provider }) else { continue }
                let pending = requested(session.token)
                for target in allowed where pending == nil || pending == target.key {
                    if Handoff.manualTarget(target.key, from: source, approved: allowed) != nil {
                        options.append(Option(session: session, destination: target.key, cancel: pending != nil))
                    }
                }
            }
            return options
        }

        func perform(_ option: Option) -> Bool {
            let session = option.session, token = session.token
            guard let live = load(path(token) + ".json"), live.token == token, live.source == session.source,
                  live.provider == session.provider, live.pid == session.pid else { return false }
            if option.cancel {
                guard requested(token) == option.destination else { return false }
                cancel(token)
                return requested(token) == nil
            }
            guard requested(token) == nil else { return false }
            writePrivate(Data(option.destination.utf8), to: path(token) + ".request")
            return requested(token) == option.destination
        }
    }

    /// Retire the previous address, including any queued request, on a new prompt or exit.
    final class Publisher {
        let directory = Directory()
        private var published: LiveSession?
        private let project = (FileManager.default.currentDirectoryPath as NSString).lastPathComponent

        func update(_ turn: SessionTurn?, account: Account) {
            if let published, published.token != turn?.token {
                directory.remove(published.token)
                self.published = nil
            }
            guard let turn else { return }
            let session = LiveSession(token: turn.token, provider: account.provider, source: account.key,
                                      project: project, pid: getpid(), busy: turn.busy)
            if session != published {
                directory.publish(session)
                published = session
            }
        }

        deinit { if let published { directory.remove(published.token) } }
    }
}
