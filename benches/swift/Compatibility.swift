import Foundation

// Run the shipping rules and codecs only against the temporary test profile.
func compatibility(_ stage: String, root: String, logs: [TokenLog], now: Date, cases: [QuotaCase]) throws {
    let dir = root + "/QuotaBar", path = dir + "/tokens.tsv"
    let key = "claude:work:1", day = TokenStats.day(now)
    let stamp = now.addingTimeInterval(0.1234567)
    if stage == "seed" {
        var settings = Settings()
        settings.names = [key: "工作"]
        settings.hidden = ["codex:old"]
        settings.menuBar = [key: true]
        settings.cursor = [.init(id: "saved", label: "Cursor")]
        settings.seen = ["Folder": .init(id: "old", since: stamp)]
        settings.language = .zh
        settings.lastUpdateCheck = stamp
        settings.latestRelease = .init(tag: "v0.7.0", digest: nil)
        settings.keys = [.init(provider: .glm, id: "key-test@api.z.ai", label: "Test")]
        settings.terminalAutoSwitch = true
        settings.terminalAccounts = [key]
        writePrivate(try JSONEncoder().encode(settings), to: dir + "/settings.json")
        let weekly = Window(kind: .weekly, used: 80, resetsAt: stamp)
        let cache = [key: Reading(windows: [weekly], at: stamp, plan: "Pro"),
                     "cursor:saved": Reading(windows: [weekly, Window(kind: .monthly, used: 10)], at: now)]
        writePrivate(try JSONEncoder().encode(cache), to: dir + "/cache.json")
        var stats = TokenStats()
        stats.days[day] = ["workBuddy": Tokens(new: 7, cached: 3), "cursor": Tokens(new: 3)]
        stats.official = [day: Tokens(new: 11, cached: 9)]
        stats.officialAt = stamp
        stats.gemini = ["session": GeminiCheckpoint(day: day, revision: "r1", replies: ["a","b"])]
        precondition(stats.scan(logs, now: now))
        precondition(stats.save(to: path))
    } else {
        let data = try Data(contentsOf: URL(fileURLWithPath: dir + "/settings.json"))
        let settings = try JSONDecoder().decode(Settings.self, from: data)
        precondition(Paths.storageName(in: root) == "QuotaBar" && settings.names[key] == "Edited")
        precondition(settings.loginItemSet == nil)
        precondition(settings.language == .zh && settings.seen["Folder"]?.since == stamp && settings.lastUpdateCheck == stamp)
        precondition(settings.keys?.first?.provider == .glm && settings.latestRelease?.tag == "v0.7.0")
        precondition(settings.switching(.claude).enabled && !settings.switching(.codex).enabled)
        precondition(settings.terminalAccounts == [key] && settings.menuBar[key] == true && settings.hidden == ["codex:old"])
        let cache = Cache.load(from: dir + "/cache.json")
        precondition(cache[key]?.plan == "Updated" && cache[key]?.windows.first?.resetsAt == stamp)
        precondition(cache["cursor:saved"]?.windows.count == 1)
        var stats = TokenStats(path: path)!
        precondition(stats.files.count == 2 && stats.officialAt == stamp && stats.gemini?["session"]?.replies == ["a","b"])
        precondition(stats.merged[day]?["cursor"]?.total == 20 && stats.days[day]?["workBuddy"]?.total == 10)
        precondition(stats.scan(logs, now: now))
        precondition(stats.days[day]?["claude"]?.total == 36 && stats.days[day]?["codex"]?.total == 321)
        precondition(stats.save(to: path))
        return
    }

    var delays: [Int] = [], windows: [[Double]] = [], keys = [KeyStore.id("sample-identity", host: "api.z.ai")]
    for p in Provider.allCases {
        let source = sources[p]!
        keys.append(Account(provider: p, id: "a:b", label: "", isCurrent: true).key)
        for age in [0,9,10,59,60,119,120,299,300,899,900,1799,1800,21599,21600,86400] {
            for current in [false,true] {
                for expired in [false,true] {
                    for trigger in [Trigger.event,.timer,.open,.manual] {
                        let delay = delayUntilQuery(age: Double(age), hasExpiredWindow: expired, isCurrent: current,
                                                    eventGap: source.eventGap, maxAge: source.maxAge, trigger: trigger)
                        delays.append(Int(delay ?? -1))
                    }
                }
            }
        }
    }
    for kind in [Window.Kind.fiveHour,.daily,.weekly,.monthly,.other] {
        for sample in cases {
            let w = Window(kind: kind, used: sample.used, resetsAt: now.addingTimeInterval(sample.reset))
            let r = Reading(windows: [w], at: now.addingTimeInterval(-sample.age))
            windows.append([w.current(now) ?? -1, Handoff.usage(r, now: now) ?? -1,
                            w.isIdle(now) ? 1 : 0, w.isHigh(now) ? 1 : 0,
                            w.isEnding(now) ? 1 : 0, w.isNotStarted(now) ? 1 : 0])
        }
    }
    let accounts = ["a","b","c"].map { Account(provider: .claude, id: $0, label: $0, home: $0, isCurrent: $0 == "a") }
    var choices: [String] = []
    for mask in 0..<32 {
        var settings = Settings()
        settings.terminalAutoSwitch = true
        for a in accounts where a.id != "a" || mask & 1 != 0 { settings.allowSharing(a) }
        settings.setCustomOrder(mask & 2 != 0, for: .claude, accounts: accounts)
        let visited: Set<String> = mask & 4 == 0 ? [] : [accounts[1].key]
        let target = Handoff.next(from: accounts[0], accounts: settings.approved(.claude, in: accounts),
                                  visited: visited, explicitLimit: mask & 8 != 0, rule: settings.switching(.claude)) { a in
            a.id == "a" ? (mask & 16 == 0 ? 99 : 100) : a.id == "b" ? 60 : 10
        }
        choices.append(target?.id ?? "-")
    }
    let report = try JSONSerialization.data(withJSONObject: ["keys": keys, "delays": delays, "windows": windows, "choices": choices])
    print(String(decoding: report, as: UTF8.self))
}
