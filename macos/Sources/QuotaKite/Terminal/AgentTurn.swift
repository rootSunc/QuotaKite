import Foundation

extension SessionTurn {
    /// Each hook is installed only for the lifetime of the foreground process.
    static func agent(_ name: String, event: JSON, cwd: String, previous: SessionTurn?) -> SessionTurn? {
        if event["parentAgentId"] is String || event["parent_id"] is String || event["subagent_id"] is String { return previous }
        let roots = event["workspace_roots"] as? [String] ?? []
        guard (event["cwd"] as? String).map(resolved) == resolved(cwd) || roots.map(resolved).contains(resolved(cwd)) else { return nil }
        if name == "agy" {
            guard let id = event["conversation_id"] as? String, UUID(uuidString: id) != nil,
                  let path = event["transcript_path"] as? String, !path.isEmpty,
                  let status = event["agent_state"] as? String,
                  ["working", "tool_use", "reviewing", "idle", "error"].contains(status),
                  (number(event["pending_input_count"]) ?? 0) == 0 else { return nil }
            let busy = !["idle", "error"].contains(status) || event["tool_confirmation_pending"] as? Bool == true ||
                (number(event["task_count"]) ?? 0) > 0 || (event["subagents"] as? [JSON] ?? []).contains { $0["status"] as? String == "running" }
            let model = (event["model"] as? JSON)?["id"] as? String
            let point = Handoff.Checkpoint(id: id, path: path, model: AntigravitySource.group(for: model) == nil ? nil : model)
            let token = previous.flatMap { $0.point == point && (!busy || $0.phase == .working) ? $0.token : nil }
            let failed = status == "error" && token != nil && point.model != nil &&
                (previous?.phase == .working || previous?.phase == .limited)
            return SessionTurn(token: token ?? UUID(), point: point, phase: busy ? .working : failed ? .limited : .ready)
        }
        let id: String?
        switch name {
        case "beforeSubmitPrompt", "stop": id = event["conversation_id"] as? String
        case "userPromptSubmitted", "agentStop", "errorOccurred": id = event["sessionId"] as? String
        case "openCodePrompt", "openCodeIdle", "openCodeBusy", "openCodeRetry": id = event["sessionID"] as? String
        default: return nil
        }
        guard let id, name.hasPrefix("openCode") ? Handoff.openCodeID(id) : UUID(uuidString: id) != nil else { return nil }
        if ["beforeSubmitPrompt", "userPromptSubmitted", "openCodePrompt"].contains(name) {
            return SessionTurn(point: .init(id: id, path: ""), phase: .working, turnID: event["generation_id"] as? String)
        }
        guard let previous, previous.point.id == id, previous.busy else { return previous }
        if let expected = previous.turnID, let generation = event["generation_id"] as? String, expected != generation { return previous }
        if name == "errorOccurred" {
            guard event["errorContext"] as? String == "model_call", let at = number(event["timestamp"]), at > 0 else { return previous }
            var pending = previous
            pending.modelErrorAt = at
            return pending
        }
        var point = previous.point
        let phase: Phase
        switch name {
        case "stop": phase = event["status"] as? String == "error" ? .limited : .ready
        case "openCodeRetry": phase = .retrying
        case "openCodeBusy": phase = .working
        case "openCodeIdle":
            let failure = event["failure"] as? String
            point.explicitLimit = failure == "quota"
            phase = point.explicitLimit || failure == "check" ? .limited : .ready
        default: phase = .ready
        }
        return SessionTurn(token: previous.token, point: point, phase: phase, turnID: previous.turnID)
    }
}

extension Handoff {
    static func openCodeID(_ id: String) -> Bool {
        id.range(of: #"\Ases_[a-zA-Z0-9]{8,64}\z"#, options: .regularExpression) != nil
    }

    static func validTranscript(_ point: Checkpoint, home: String) -> Bool {
        guard UUID(uuidString: point.id) != nil, point.path.hasPrefix("/") else { return false }
        let file = URL(fileURLWithPath: resolved(point.path))
        guard ["transcript.jsonl", "transcript_full.jsonl"].contains(file.lastPathComponent),
              (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true else { return false }
        let root = resolved(home) + "/.gemini/"
        return ["antigravity-cli", "antigravity"].contains { folder in
            file.deletingLastPathComponent().path == root + folder + "/brain/" + point.id + "/.system_generated/logs"
        }
    }
}
