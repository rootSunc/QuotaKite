import Foundation

/// A request belongs to a single turn. Its token survives completion but never the next prompt.
struct SessionTurn: Codable, Equatable {
    enum Phase: String, Codable { case working, retrying, ready, limited }
    var token = UUID()
    let point: Handoff.Checkpoint
    let phase: Phase
    var turnID: String?
    var modelErrorAt: Double?
    var busy: Bool { phase == .working || phase == .retrying }

    static func claude(_ event: JSON, cwd: String, previous: SessionTurn?) -> SessionTurn? {
        guard event["agent_id"] == nil else { return previous }
        guard let name = event["hook_event_name"] as? String, ["UserPromptSubmit", "Stop", "StopFailure", "Interrupt"].contains(name),
              let dir = event["cwd"] as? String, resolved(dir) == resolved(cwd),
              let id = event["session_id"] as? String, let path = event["transcript_path"] as? String else { return nil }
        let failure = Handoff.claudeFailure(event, cwd: cwd)
        let point = failure ?? Handoff.Checkpoint(id: id, path: path)
        if name == "UserPromptSubmit" { return SessionTurn(point: point, phase: .working) }
        if let previous, previous.point.id != id || previous.point.path != path { return previous }
        return SessionTurn(token: previous?.token ?? UUID(), point: point, phase: failure == nil ? .ready : .limited)
    }

    static func codex(_ event: JSON, root: Handoff.Checkpoint, previous: SessionTurn?) -> SessionTurn? {
        guard let params = event["params"] as? JSON, params["threadId"] as? String == root.id else { return previous }
        let method = event["method"] as? String, turn = params["turn"] as? JSON
        let id = turn?["id"] as? String
        if method == "thread/status/changed", (params["status"] as? JSON)?["type"] as? String == "active" {
            return previous?.phase == .working ? previous : SessionTurn(point: root, phase: .working)
        }
        if method == "turn/started" {
            if let id, previous?.turnID == id { return previous }
            var next = SessionTurn(point: root, phase: .working, turnID: id)
            if let previous, previous.phase == .working, previous.turnID == nil { next.token = previous.token }
            return next
        }
        guard method == "turn/completed", let status = turn?["status"] as? String,
              ["completed", "interrupted", "failed"].contains(status) else { return previous }
        if let previous, let expected = previous.turnID, expected != id || previous.phase != .working { return previous }
        let phase: Phase = Handoff.codexFailure(event, thread: root.id) ? .limited : .ready
        return SessionTurn(token: previous?.token ?? UUID(), point: root, phase: phase, turnID: id)
    }
}
