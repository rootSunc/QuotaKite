import Foundation

struct ShellIntegration {
    let profile: String
    private static let start = "\n# >>> QuotaKite terminal >>>\n"
    private static let end = "# <<< QuotaKite terminal <<<\n"
    private var file: URL { URL(fileURLWithPath: profile).resolvingSymlinksInPath() }
    private var contents: String { (try? String(contentsOf: file, encoding: .utf8)) ?? "" }
    var installed: Bool { contents.contains(Self.start) }
    var needsUpdate: Bool {
        let text = contents
        return text.contains(Self.start) && !text.contains(Self.start + "# v2\n")
    }

    static func block(binary: String) -> String {
        let path = AccountSetup.quote(binary)
        let functions = TerminalAgent.commands.map { name in
            let count = name == "opencode" ? 2 : 1
            return """
            if ! alias \(name) >/dev/null 2>&1 && ! typeset -f \(name) >/dev/null 2>&1; then
              function \(name) {
                if [ -t 0 ] && [ -t 1 ] && [ -x \(path) ] && [ "$#" -le \(count) ]; then
                  \(path) --terminal \(name) "$@"
                else
                  command \(name) "$@"
                fi
              }
            fi
            """
        }.joined(separator: "\n")
        return start + "# v2\n" + functions + "\n" + end
    }

    static func edit(_ text: String, binary: String, install: Bool) throws -> String {
        let parts = text.components(separatedBy: start)
        if parts.count == 1 && !text.contains(end) { return install ? text + block(binary: binary) : text }
        guard parts.count == 2, text.components(separatedBy: end).count == 2,
              let range = parts[1].range(of: end) else { throw CocoaError(.fileReadCorruptFile) }
        let suffix = String(parts[1][range.upperBound...])
        return parts[0] + (install ? block(binary: binary) : "") + suffix
    }

    func setInstalled(_ install: Bool) throws {
        guard let binary = Bundle.main.executablePath else { throw CocoaError(.fileNoSuchFile) }
        let existing = FileManager.default.fileExists(atPath: file.path) ? try String(contentsOf: file, encoding: .utf8) : ""
        let result = try Self.edit(existing, binary: binary, install: install)
        try result.write(to: file, atomically: true, encoding: .utf8)
    }
}
