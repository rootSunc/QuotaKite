import Foundation

setvbuf(stdout, nil, _IOLBF, 0)
let args = CommandLine.arguments
if args.contains("--probe") { panelProbe(args); exit(0) }
if args[1] == "--fixture" { _ = readLine(); exit(0) }
if args[1] == "--poll" { poll(args[2]); exit(0) }
let root = args[1]
let now = Date(timeIntervalSince1970: 1798200000) // 2026-12-25 12:00 UTC
let checkpoint = root + "/checkpoint-swift.tsv"
let mixed = args.contains("--mixed") || args.last?.hasPrefix("tokens-") == true
let folders = ["claude", "codex", "kimi", "kimi-legacy", "workbuddy", "grok"]
let providers = mixed ? ["claude", "codex", "kimi", "workBuddy", "cursor"] : ["claude", "codex"]
let all = tokenLogs.prefix(mixed ? 6 : 2).enumerated().map { index, source in
    let folder = root + "/" + folders[index]
    return TokenLog(provider: source.provider, marker: source.marker, files: {
        source.provider == .cursor ? [folder + "/daemon.log", folder + "/daemon.log.1"] : jsonLogs([folder])
    }, parse: source.parse)
}
let one = [TokenLog(provider: .claude, marker: all[0].marker, files: { [root + "/claude/0/0.jsonl"] }, parse: all[0].parse)]
// Freeze existing RuleTests and HandoffTests behavior before porting it.
struct QuotaCase: Decodable {
    let age, reset: Double
    let used, display, handoff: Double?
}
let cases = try JSONDecoder().decode([QuotaCase].self, from: Data(contentsOf: URL(fileURLWithPath: "benches/fixtures/windows.json")))
if args.count == 4 && args[2] == "--compat" {
    if args[3] == "terminal" {
        try terminalReplay(root)
    } else if args[3] == "providers" {
        try providerReplay(root, now: now)
    } else if mixed {
        try tokenReplay(args[3], root: root, logs: all, now: now)
    } else {
        try compatibility(args[3], root: root, logs: all, now: now, cases: cases)
    }
    exit(0)
}
for sample in cases {
    let window = Window(kind: .weekly, used: sample.used, resetsAt: now.addingTimeInterval(sample.reset))
    let reading = Reading(windows: [window], at: now.addingTimeInterval(-sample.age))
    precondition(window.current(now) == sample.display && Handoff.usage(reading, now: now) == sample.handoff)
}
let inputs = try ["claude", "codex"].map { try Data(contentsOf: URL(fileURLWithPath: root + "/" + $0 + ".sample")) }
var stats = TokenStats()
while let command = readLine() {
    autoreleasepool {
        if command == "fresh" { stats = TokenStats() }
        let start = DispatchTime.now().uptimeNanoseconds
        switch command {
        case "parse":
            var sum = 0
            for _ in 0..<10000 {
                sum += claudeTokens(inputs[0])!.tokens.total + codexTokens(inputs[1])!.tokens.total
            }
            precondition(sum == 6230000)
        case "fresh", "all": _ = stats.scan(all, now: now)
        case "one": _ = stats.scan(one, now: now)
        case "save": precondition(stats.save(to: checkpoint))
        case "load": stats = TokenStats(path: checkpoint)!
        default: fatalError("Unknown command")
        }
        let ns = DispatchTime.now().uptimeNanoseconds - start
        let days = stats.days.mapValues { values in
            providers.map { name in
                let t = values[name] ?? Tokens()
                return ["new": t.new, "cached": t.cached]
            }
        }
        let json = try! JSONSerialization.data(withJSONObject: days)
        print(ns, stats.files.count, String(decoding: json, as: UTF8.self))
    }
}
