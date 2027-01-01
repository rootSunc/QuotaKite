import Foundation

/// Some interactive Cursor versions dispatch prompt and stop events only
/// when those hooks occur in the user or project configuration.
struct CursorHooks {
    var path = Paths.home + "/.cursor/hooks.json"
    var binary = Bundle.main.executablePath ?? ""
    static let events = ["sessionStart", "beforeSubmitPrompt", "stop", "sessionEnd"]

    private func command(_ event: String) -> String {
        AccountSetup.quote(binary) + " --quota-hook cursor-" + event
    }

    var installed: Bool {
        guard let hooks = json(FileManager.default.contents(atPath: path))?["hooks"] as? JSON else { return false }
        return Self.events.allSatisfy { event in
            (hooks[event] as? [JSON])?.contains { $0["command"] as? String == command(event) } == true
        }
    }

    func setInstalled(_ install: Bool) throws {
        let fm = FileManager.default, file = URL(fileURLWithPath: path)
        guard !binary.isEmpty, (try? fm.destinationOfSymbolicLink(atPath: path)) == nil else { throw CocoaError(.fileWriteNoPermission) }
        let original = fm.fileExists(atPath: path) ? try Data(contentsOf: file) : nil
        guard var root = original == nil ? ["version": 1] : json(original),
              root["version"] == nil || number(root["version"]) == 1,
              var hooks = root["hooks"] == nil ? [:] : root["hooks"] as? JSON else { throw CocoaError(.fileReadCorruptFile) }
        for event in Self.events {
            guard var list = hooks[event] == nil ? [] : hooks[event] as? [JSON] else { throw CocoaError(.fileReadCorruptFile) }
            list.removeAll { $0["command"] as? String == command(event) }
            if install { list.append(["command": command(event)]) }
            hooks[event] = list.isEmpty ? nil : list
        }
        root["hooks"] = hooks
        let data = try JSONSerialization.data(withJSONObject: root, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        try fm.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard fm.contents(atPath: path) == original else { throw CocoaError(.fileWriteUnknown) }
        try data.write(to: file, options: .atomic)
    }
}
