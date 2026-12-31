import AppKit

setvbuf(stdout, nil, _IOLBF, 0)
let arguments = CommandLine.arguments
if arguments.dropFirst().first == "--quota-hook" { Terminal.hook(); exit(0) }
if arguments.count >= 3, arguments[1] == "--terminal", let provider = Provider(rawValue: arguments[2]),
   [.claude, .codex].contains(provider) {
    exit(Terminal.run(provider, Array(arguments.dropFirst(3))))
}
let app = NSApplication.shared
app.setActivationPolicy(.accessory)

if arguments.contains("--once") || arguments.contains("--tokens") || arguments.contains("--png") {
    Debug.run(arguments)
} else {
    let delegate = AppDelegate()
    app.delegate = delegate
    app.run()
}
