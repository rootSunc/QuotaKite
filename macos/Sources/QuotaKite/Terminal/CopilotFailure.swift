import Foundation

/// Copilot runs errorOccurred before retrying. Only a subsequent terminal
/// session.error can release the turn. Never persist any part of the log.
final class CopilotFailure {
    private var last: (turn: SessionTurn, date: Date, result: SessionTurn)?

    func check(_ turn: SessionTurn, home: String = Paths.home) -> SessionTurn {
        guard turn.phase == .working, turn.modelErrorAt != nil, UUID(uuidString: turn.point.id) != nil else { return turn }
        let path = home + "/.copilot/session-state/" + turn.point.id + "/events.jsonl"
        guard let date = modified(path) else { return turn }
        if let last, last.turn == turn, last.date == date { return last.result }
        guard let file = FileHandle(forReadingAtPath: path) else { return turn }
        defer { try? file.close() }
        let bound: UInt64 = 65536
        guard let size = try? file.seekToEnd(), (try? file.seek(toOffset: size > bound ? size - bound : 0)) != nil,
              let data = try? file.read(upToCount: Int(bound)) else { return turn }
        let result = Self.completion(turn, tail: data)
        last = (turn, date, result)
        return result
    }

    static func completion(_ turn: SessionTurn, tail: Data) -> SessionTurn {
        guard let at = turn.modelErrorAt else { return turn }
        for line in tail.split(separator: 10).reversed() {
            guard let event = json(Data(line)), let type = event["type"] as? String else { return turn }
            if ["session.usage_checkpoint", "hook.start", "hook.end"].contains(type) { continue }
            guard type == "session.error", event["agentId"] == nil,
                  let stamp = event["timestamp"] as? String,
                  let time = try? Date(stamp, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)),
                  (time.timeIntervalSince1970 * 1000).rounded() >= at,
                  let data = event["data"] as? JSON, data["parentToolCallId"] == nil,
                  let kind = data["errorType"] as? String, data["eligibleForAutoSwitch"] as? Bool != true else { return turn }
            let code = data["errorCode"] as? String ?? data["providerErrorCode"] as? String
            let explicit = ["quota_exceeded", "session_quota_exceeded"].contains(code ?? "")
            let limited = (kind == "quota" && (explicit || code == nil)) ||
                (kind == "query" && number(data["statusCode"]) == 402 && explicit)
            var point = turn.point
            point.explicitLimit = limited && explicit
            return SessionTurn(token: turn.token, point: point, phase: limited ? .limited : .ready)
        }
        return turn
    }
}
