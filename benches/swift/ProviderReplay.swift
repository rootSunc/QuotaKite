import Foundation

func providerReplay(_ root: String, now: Date) throws {
    let bytes = try Data(contentsOf: URL(fileURLWithPath: root + "/providers.json"))
    let fixtures = try JSONSerialization.jsonObject(with: bytes) as! [JSON]
    let result: [Any] = try fixtures.map { item in
        let v = item["value"] as? JSON ?? [:]
        let text = item["value"] as? String ?? ""
        let r: Reading?
        switch item["source"] as! String {
        case "claude": r = ClaudeSource.parseLive(try JSONSerialization.data(withJSONObject: v), at: now)
        case "cache": r = ClaudeSource.parseCache(v, accountID: item["account"] as! String)
        case "tail": r = CodexSource.lastReading(in: Data(text.utf8))
        case "codex": r = CodexSource.parse(v, at: now)
        case "cursor": r = CursorSource.parse(period: v["period"] as? JSON, summary: v["summary"] as? JSON, at: now)
        case "antigravity": r = AntigravitySource.parse(v, at: now)
        case "copilot": r = CopilotSource.parse(v, at: now)
        case "windsurf": r = WindsurfSource.parse(v, at: now)
        case "kiro": r = KiroSource.parse(v, at: now)
        case "amp": r = AmpSource.parse(text, at: now)
        case "grok": r = GrokSource.parse(billing: v, at: now)
        case "command": r = GrokSource.parse(command: v, at: now)
        case "kimi": r = KimiSource.parse(v, at: now)
        case "workBuddy": r = WorkBuddySource.parse(v, at: now)
        case "glm": r = GLMSource.parse(v, at: now)
        case "openCodeGo": r = OpenCodeGoSource.parse(v, at: now)
        default: fatalError("Unknown source")
        }
        guard let r else { return NSNull() }
        let windows: [[Any]] = r.windows.map { w in
            [w.kind.rawValue, w.group as Any, w.used as Any, w.resetsAt?.timeIntervalSince1970 as Any, w.credits as Any]
        }
        return [r.plan as Any, r.at.timeIntervalSince1970, windows] as [Any]
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: result))
}
