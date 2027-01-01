import XCTest
@testable import QuotaKite

/// These samples follow real response formats with fictitious account details.
final class ProviderTests: XCTestCase {
    override func setUp() { Language.current = .zh }

    private func parse(_ text: String) -> JSON { json(Data(text.utf8))! }
    private let now = Date(timeIntervalSince1970: 1_798_000_000)

    func testClaudePluginFile() {
        let reading = ClaudeSource.parseLive(Data(#"{"version":2,"windows":[{"kind":"five_hour","percentUsed":12.5,"resetsAt":"2026-12-24T22:50:00.000Z"},{"kind":"seven_day","percentUsed":69},{"kind":"spend_limit","percentUsed":99}]}"#.utf8), at: now)
        XCTAssertEqual(reading?.windows.map(\.label), ["5 小时", "每周"])
        XCTAssertEqual(reading?.windows.map(\.used), [12.5, 69])
        XCTAssertEqual(reading?.windows[0].resetsAt, Date(timeIntervalSince1970: 1_798_152_600))
        XCTAssertNil(ClaudeSource.parseLive(Data("{\"windo".utf8), at: now), "写了一半的文件不能当作数据")
        XCTAssertNil(ClaudeSource.parseLive(Data(#"{"windows":[{"kind":"five_hour","percentUsed":13}]}"#.utf8), at: now), "Older plugins could save the wrong account")
    }

    func testClaudeDesktopAccounts() throws {
        let fm = FileManager.default, folder = NSTemporaryDirectory() + UUID().uuidString
        try fm.createDirectory(atPath: folder, withIntermediateDirectories: true)
        defer { try? fm.removeItem(atPath: folder) }
        func write(_ name: String, _ text: String, age: TimeInterval) throws {
            try Data(text.utf8).write(to: URL(fileURLWithPath: folder + "/" + name))
            try fm.setAttributes([.modificationDate: now.addingTimeInterval(-age)], ofItemAtPath: folder + "/" + name)
        }
        try write("user-1_org-1.json", #"{"version":2,"desktop":{"email":"old@example.com"},"windows":[]}"#, age: 3600)
        try write("user-2_org-2.json", #"{"version":2,"desktop":{"email":"work@example.com"},"windows":[]}"#, age: 60)
        try write("user-3_org-3.json", #"{"version":2,"windows":[]}"#, age: 1)
        try write("user-4_org-4.json", #"{"windows":[]}"#, age: 1)
        try write("user-5_org-5.json", #"{"version":2,"desktop":{"email":"gone@example.com"},"windows":[]}"#, age: 8 * 86400)
        try write(".user-6_org-6.json", #"{"version":2,"desktop":{"email":"temp@example.com"},"windows":[]}"#, age: 1)
        let found = ClaudeSource.desktopAccounts(in: folder, now: now)
        XCTAssertEqual(found, [
            Account(provider: .claude, id: "user-2_org-2", label: "work@example.com", home: nil, isCurrent: true, isDesktop: true),
            Account(provider: .claude, id: "user-1_org-1", label: "old@example.com", home: nil, isCurrent: false, isDesktop: true),
        ])
        guard case .failed(.renew("Claude"), _) = ClaudeSource().remote(found[0]) else { return XCTFail("The CLI can't query a desktop account") }
        var settings = Settings()
        settings.terminalAutoSwitch = true
        settings.terminalAccounts = Set(found.map(\.key))
        XCTAssertEqual(Handoff.accounts(settings) { _ in found }, [])
    }

    func testClaudeCacheBelongsToAccount() {
        let config = parse(#"{"oauthAccount":{"organizationType":"claude_team"},"cachedUsageUtilization":{"fetchedAtMs":1798000000000,"accountUuid":"user-1","utilization":{"five_hour":{"utilization":10,"resets_at":"2026-12-24T17:30:00.123456+00:00"},"seven_day":{"utilization":59,"resets_at":null},"seven_day_opus":null}}}"#)
        let reading = ClaudeSource.parseCache(config, accountID: "user-1_org-1")
        XCTAssertEqual(reading?.windows.map(\.used), [10, 59])
        XCTAssertEqual(reading?.plan, "Team")
        XCTAssertEqual(reading?.at, now)
        XCTAssertNil(ClaudeSource.parseCache(config, accountID: "user-2_org-1"), "换账户后不能沿用旧账户的缓存")
    }

    func testCodexLogUsesLastCodexLimit() {
        func line(_ time: String, _ id: String, _ used: Int) -> String {
            #"{"timestamp":"\#(time)","payload":{"type":"token_count","rate_limits":{"limit_id":"\#(id)","primary":{"used_percent":\#(used),"window_minutes":10080,"resets_at":1798483887},"secondary":null,"plan_type":"pro"}}}"#
        }
        let log = ["half a line", line("2026-12-24T10:00:00.1Z", "codex", 80), line("2026-12-24T11:00:00.1Z", "codex", 85), line("2026-12-24T12:00:00.1Z", "other_model", 3), #"{"timestamp":"x"}"#].joined(separator: "\n")
        let reading = CodexSource.lastReading(in: Data(log.utf8))
        XCTAssertEqual(reading?.windows, [Window(kind: .weekly, used: 85, resetsAt: Date(timeIntervalSince1970: 1798483887))])
        XCTAssertEqual(reading?.at, isoDate("2026-12-24T11:00:00Z"))
        XCTAssertNil(CodexSource.lastReading(in: Data("没有额度".utf8)))
    }

    func testCodexAppServer() {
        let reading = CodexSource.parse(parse(#"{"primary":{"usedPercent":40,"windowDurationMins":300,"resetsAt":1798483887},"secondary":{"usedPercent":85,"windowDurationMins":10080,"resetsAt":1798483887},"planType":"pro"}"#), at: now)
        XCTAssertEqual(reading?.windows.map(\.label), ["5 小时", "每周"])
        XCTAssertEqual(reading?.plan, "Pro")
    }

    func testCursorWeeklyPlanIgnoresBillingSummary() {
        let period = parse(#"{"billingCycleStart":"1797800000000","billingCycleEnd":"1798404800000","planUsage":{"totalPercentUsed":70.4}}"#)
        let summary = parse(#"{"membershipType":"super","billingCycleEnd":"2027-01-10T00:00:00.000Z","individualUsage":{"plan":{"totalPercentUsed":0}}}"#)
        let reading = CursorSource.parse(period: period, summary: summary, at: now)
        XCTAssertEqual(reading?.plan, "Super")
        XCTAssertEqual(reading?.windows, [Window(kind: .weekly, used: 70.4, resetsAt: Date(timeIntervalSince1970: 1_798_404_800))])
        let incomplete = parse(#"{"billingCycleStart":"1797800000000","billingCycleEnd":"1798404800000"}"#)
        XCTAssertNil(CursorSource.parse(period: incomplete, summary: summary, at: now))
        XCTAssertNil(CursorSource.parse(period: [:], summary: summary, at: now))
    }

    func testCursorUltraUsesPeriodToDistinguishPlans() {
        let summary = parse(#"{"membershipType":"ultra","individualUsage":{"plan":{"totalPercentUsed":91}}}"#)
        let weekly = parse(#"{"billingCycleStart":"1797800000000","billingCycleEnd":"1798404800000","planUsage":{"totalPercentUsed":0}}"#)
        let monthly = parse(#"{"billingCycleStart":"1797800000000","billingCycleEnd":"1800478400000"}"#)
        XCTAssertEqual(CursorSource.parse(period: weekly, summary: summary, at: now)?.windows, [Window(kind: .weekly, used: 0, resetsAt: Date(timeIntervalSince1970: 1_798_404_800))])
        XCTAssertEqual(CursorSource.parse(period: monthly, summary: summary, at: now)?.windows, [Window(kind: .monthly, used: 91, resetsAt: Date(timeIntervalSince1970: 1_800_478_400))])
        XCTAssertNil(CursorSource.parse(period: nil, summary: summary, at: now))
    }

    func testCursorLegacyMonthlyPlan() {
        let period = parse(#"{"billingCycleStart":"1797800000000","billingCycleEnd":"1800478400000","planUsage":{"totalPercentUsed":32}}"#)
        let summary = parse(#"{"membershipType":"pro","billingCycleEnd":"2027-01-10T00:00:00.000Z","individualUsage":{"plan":{"totalPercentUsed":18}}}"#)
        let reading = CursorSource.parse(period: period, summary: summary, at: now)
        XCTAssertEqual(reading?.plan, "Pro")
        XCTAssertEqual(reading?.windows, [Window(kind: .monthly, used: 32, resetsAt: Date(timeIntervalSince1970: 1_800_478_400))])
        let fallback = CursorSource.parse(period: [:], summary: summary, at: now)
        XCTAssertEqual(fallback?.windows, [Window(kind: .monthly, used: 18, resetsAt: isoDate("2027-01-10T00:00:00Z"))])
        XCTAssertNil(CursorSource.parse(period: [:], summary: nil, at: now))
    }

    func testAntigravityConvertsRemainingToUsed() {
        let reading = AntigravitySource.parse(parse(#"{"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":1,"reset_time":"2026-12-24T22:00:00Z"},{"window":"weekly","remaining_fraction":0.13}]},{"name":"Claude and GPT models","buckets":[{"window":"5h","remaining_fraction":0}]}]}}}"#), at: now)
        XCTAssertEqual(reading?.windows.map(\.label), ["Gemini 5 小时", "Gemini 每周", "Claude/GPT 5 小时"])
        XCTAssertEqual(reading!.windows.map { $0.used!.rounded() }, [0, 87, 100])
    }

    func testCopilot() {
        let free = CopilotSource.parse(parse(#"{"copilot_plan":"business","quota_reset_date_utc":"2027-01-01T00:00:00.000Z","quota_snapshots":{"premium_interactions":{"unlimited":true,"percent_remaining":100,"credits_used":50}}}"#), at: now)
        XCTAssertNil(free!.windows[0].used)
        XCTAssertEqual(free?.windows[0].unlimitedText, "不限量 · 已用 50 credits")
        let limited = CopilotSource.parse(parse(#"{"quota_snapshots":{"premium_interactions":{"unlimited":false,"percent_remaining":25.5}}}"#), at: now)
        XCTAssertEqual(limited?.windows[0].used, 74.5)
    }

    func testGitHubHosts() {
        let two = CopilotSource.parseHosts("ghe.corp.com:\n    users:\n        nope:\n    user: nope\ngithub.com:\n    git_protocol: ssh\n    users:\n        alice:\n            oauth_token: x\n        bob:\n    user: bob\n")
        XCTAssertEqual(two.users, ["alice", "bob"])
        XCTAssertEqual(two.active, "bob")
        XCTAssertEqual(CopilotSource.parseHosts("github.com:\n    oauth_token: x\n    user: solo\n").users, ["solo"])
        XCTAssertEqual(CopilotSource.parseHosts("").users, [])
    }

    // The following samples use published formats and have only been tested offline.
    func testGrok() {
        let billing = GrokSource.parse(billing: parse(#"{"config":{"creditUsagePercent":42.5,"currentPeriod":{"start":"2026-12-20T00:00:00Z","end":"2026-12-27T00:00:00Z"}}}"#), at: now)
        XCTAssertEqual(billing?.windows, [Window(kind: .weekly, used: 42.5, resetsAt: isoDate("2026-12-27T00:00:00Z"))])
        XCTAssertNil(GrokSource.parse(billing: parse(#"{"config":{"currentPeriod":{"start":"2026-12-20T00:00:00Z","end":"2026-12-27T00:00:00Z"}}}"#), at: now), "没有百分比时用量未知，不能显示 0%")
        let command = GrokSource.parse(command: parse(#"{"status":"ok","plan":"Super","period":"weekly","usedPercent":68.31,"partialFailure":null}"#), at: now)
        XCTAssertEqual(command?.windows, [Window(kind: .weekly, used: 68.31)])
        XCTAssertEqual(command?.plan, "Super")
        XCTAssertNil(GrokSource.parse(command: parse(#"{"status":"ok","usedPercent":1,"partialFailure":"stale"}"#), at: now))
        XCTAssertNil(GrokSource.parse(command: parse(#"{"status":"modelEndpoint"}"#), at: now))
        let login = GrokSource.login(parse(#"{"https://accounts.x.ai/sign-in":{"key":"old"},"https://auth.x.ai::id":{"key":"new"}}"#))
        XCTAssertEqual(login?["key"] as? String, "new")
    }

    func testCodeBuddy() {
        let reading = WorkBuddySource.parse(parse(#"{"code":0,"data":{"SubscriptionPackageName":"体验版","Packages":[{"CycleTotalCapacity":"500","CycleRemainCapacity":"450","CycleUsedCapacity":"50"},{"CycleTotalCapacity":"500","CycleRemainCapacity":"300"}]}}"#), at: now)
        XCTAssertEqual(reading?.windows, [Window(kind: .other, used: 25)])
        XCTAssertEqual(reading?.plan, "体验版")
        XCTAssertNil(WorkBuddySource.parse(parse(#"{"code":0,"data":{"Packages":[]}}"#), at: now), "没有资源包时用量未知")
        XCTAssertNil(WorkBuddySource.user(parse(#"{"account":{"uid":""}}"#)))
    }

    func testKimi() {
        let ratios = KimiSource.parse(parse(#"{"usages":{"limit_5h":{"used_ratio":0.625},"limit_7d":{"used_ratio":0.125,"reset_time":"2026-12-28T00:00:00Z"},"limit_month_total":{"used_ratio":0.5}}}"#), at: now)
        XCTAssertEqual(ratios?.windows.map(\.kind), [.fiveHour, .weekly, .monthly])
        XCTAssertEqual(ratios?.windows.map(\.used), [62.5, 12.5, 50])
        let counts = KimiSource.parse(parse(#"{"usage":{"limit":"100","used":"25"},"limits":[{"window":{"duration":300,"timeUnit":"TIME_UNIT_MINUTE"},"detail":{"limit":"200","remaining":"50"}}]}"#), at: now)
        XCTAssertEqual(counts?.windows.map(\.used), [75, 25])
        XCTAssertNil(KimiSource.parse([:], at: now))
    }

    func testOpenCodeGo() {
        let reading = OpenCodeGoSource.parse(parse(#"{"usage":{"rolling":{"percent":0.5,"resetsAt":"2026-12-25T05:00:00.000Z"},"monthly":{"percent":80}}}"#), at: now)
        XCTAssertEqual(reading?.windows.map(\.kind), [.fiveHour, .monthly])
        XCTAssertEqual(reading?.windows.map(\.used), [0.5, 80], "单位已经是百分比")
        XCTAssertEqual(OpenCode.secret(["type": "api", "key": "k"]), "k")
        XCTAssertEqual(OpenCode.secret(["type": "oauth", "access": "a", "expires": 1_798_000_001_000], now: now), "a")
        XCTAssertNil(OpenCode.secret(["type": "oauth", "access": "a", "expires": 1_797_999_999_000], now: now))
    }

    func testGLM() {
        let reading = GLMSource.parse(parse(#"{"code":200,"success":true,"data":{"level":"lite","limits":[{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":25,"nextResetTime":1798010000000},{"type":"CREDIT_LIMIT","unit":6,"number":1,"usage":10000,"currentValue":1050,"percentage":10},{"type":"TIME_LIMIT","unit":5,"number":1,"usage":1000,"currentValue":224,"percentage":22},{"type":"NEW","unit":1,"number":1,"percentage":1}]}}"#), at: now)
        XCTAssertEqual(reading?.windows.map(\.kind), [.fiveHour, .weekly, .monthly])
        XCTAssertEqual(reading!.windows.map { ($0.used! * 10).rounded() }, [250, 105, 224])
        XCTAssertEqual(reading?.windows.map(\.group), [nil, nil, "MCP"])
        XCTAssertEqual(reading?.windows[0].resetsAt, Date(timeIntervalSince1970: 1_798_010_000))
        XCTAssertEqual(reading?.plan, "Lite")
    }

    func testGLMKeyOnlyFromOfficialHosts() {
        func login(_ url: String) -> GLMSource.Login? { GLMSource.claude(["env": ["ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": "k"]]) }
        XCTAssertEqual(login("https://api.z.ai/api/anthropic")?.host, "api.z.ai")
        XCTAssertEqual(login("https://open.bigmodel.cn/api/anthropic")?.host, "open.bigmodel.cn")
        XCTAssertNil(login("https://api.z.ai.example.com/api"))
        XCTAssertNil(login("http://api.z.ai/api/anthropic"))
        XCTAssertNil(GLMSource.claude(["env": ["ANTHROPIC_AUTH_TOKEN": "k"]]), "没改地址的是 Anthropic 的密钥")
        XCTAssertFalse(GLMSource.id(.init(key: "secret", host: "", label: "")).contains("secret"))
    }

    func testAmp() {
        let tier = AmpSource.parse("Signed in as me@example.com\nAmp Megawatt Tier: agent usage $15 of $20 remaining (75%), orb usage 750h of 1,500h a1.small orb hours remaining (50%) - period 2026-12-13 to 2027-01-13, resets upon renewal in 19 days\n", at: now)
        XCTAssertEqual(tier?.windows, [Window(kind: .monthly, used: 25, resetsAt: isoDate("2027-01-13T00:00:00Z")), Window(kind: .monthly, group: "Orb", used: 50, resetsAt: isoDate("2027-01-13T00:00:00Z"))])
        XCTAssertEqual(tier?.plan, "Megawatt")
        XCTAssertEqual(AmpSource.parse("\u{1B}[1m**Amp Free:**\u{1B}[0m $6/$10 remaining (replenishes +$0.5/hour)", at: now)!.windows[0].used!, 40, accuracy: 0.001)
        XCTAssertEqual(AmpSource.parse("Amp Free: 61% remaining today (resets daily)", at: now)?.windows, [Window(kind: .daily, group: "Free", used: 39)])
        XCTAssertNil(AmpSource.parse("Signed in as me@example.com\nIndividual credits: $12 remaining", at: now))
    }

    func testKiro() {
        func used(_ extra: String) -> Double? {
            KiroSource.parse(parse(#"{"nextDateReset":1.7988E9,"subscriptionInfo":{"subscriptionTitle":"KIRO POWER"},"usageBreakdownList":[{"resourceType":"CREDIT","usageLimitWithPrecision":1000.0,\#(extra)}]}"#), at: now)?.windows[0].used
        }
        XCTAssertEqual(used(#""currentUsageWithPrecision":250.0"#), 25)
        XCTAssertEqual(used(#""currentUsageWithPrecision":1300.5,"currentOveragesWithPrecision":300.5"#), 100, "超额部分不算在套餐里")
        XCTAssertEqual(used(#""currentUsageWithPrecision":600.0,"bonuses":[{"usageLimit":500}]"#), 40)
        XCTAssertEqual(KiroSource.endpoint(nil), "https://codewhisperer.us-east-1.amazonaws.com/")
        XCTAssertEqual(KiroSource.endpoint("arn:aws:codewhisperer:eu-central-1:1:profile/x"), "https://q.eu-central-1.amazonaws.com/")
        XCTAssertNil(KiroSource.endpoint("arn:aws:codewhisperer:evil.com/:1:profile/x"))
    }

    func testWindsurf() {
        let quota = WindsurfSource.parse(parse(#"{"planName":"Pro","quotaUsage":{"dailyRemainingPercent":9,"weeklyRemainingPercent":54,"dailyResetAtUnix":1798080000}}"#), at: now)
        XCTAssertEqual(quota?.windows, [Window(kind: .daily, used: 91, resetsAt: Date(timeIntervalSince1970: 1_798_080_000)), Window(kind: .weekly, used: 46)])
        let counts = WindsurfSource.parse(parse(#"{"endTimestamp":1798500000000,"usage":{"messages":500,"usedMessages":125,"flowActions":0}}"#), at: now)
        XCTAssertEqual(counts?.windows, [Window(kind: .monthly, group: "Chat", used: 25, resetsAt: Date(timeIntervalSince1970: 1_798_500_000))])
        XCTAssertNil(WindsurfSource.parse(parse(#"{"planName":"Free"}"#), at: now))
    }
}
