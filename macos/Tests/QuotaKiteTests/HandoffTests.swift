import XCTest
@testable import QuotaKite

final class HandoffTests: XCTestCase {
    let a = Account(provider: .claude, id: "a", label: "A", isCurrent: true)
    let b = Account(provider: .claude, id: "b", label: "B", home: "/b", isCurrent: false)
    let c = Account(provider: .claude, id: "c", label: "C", home: "/c", isCurrent: false)
    let id = "77777777-1111-4444-8888-222222222222"

    func testLegacySwitchMigratesAndToolsRemainIndependent() throws {
        let json = #"{"names":{},"hidden":[],"menuBar":{},"cursor":[],"seen":{},"terminalAutoSwitch":true,"terminalAccounts":["claude:a","claude:b","codex:a","codex:b"]}"#
        var settings = try JSONDecoder().decode(Settings.self, from: Data(json.utf8))
        let x = Account(provider: .codex, id: "a", label: "A", isCurrent: true)
        let y = Account(provider: .codex, id: "b", label: "B", home: "/b", isCurrent: false)
        let group = [a, b, x, y]
        XCTAssertTrue(TerminalAgent.providers.allSatisfy { settings.switching($0).enabled })
        settings.updateSwitching(.claude) { $0.enabled = false }
        settings = try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(settings))
        XCTAssertNil(settings.terminalAutoSwitch)
        XCTAssertEqual(Handoff.accounts(settings) { _ in group }, [x, y])
        XCTAssertEqual(Handoff.shared(settings) { _ in group }, group)
        XCTAssertEqual(Handoff.manualTarget(b.key, from: a, approved: Handoff.shared(settings) { _ in group }), b)
        for tool in TerminalAgent.providers {
            var fresh = Settings()
            fresh.updateSwitching(tool) { $0.enabled = true }
            XCTAssertEqual(TerminalAgent.providers.filter { fresh.switching($0).enabled }, [tool])
        }
    }

    func testPriorityIsPersistentAndSkipsIneligibleAccounts() throws {
        let group = [a, b, c]
        var settings = Settings()
        settings.terminalAccounts = [a.key, b.key, c.key]
        settings.setCustomOrder(true, for: .claude, accounts: group)
        settings.move(b, by: -1, accounts: group)
        settings.move(b, by: -1, accounts: group)
        settings.updateSwitching(.claude) { $0.enabled = true }
        settings = try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(settings))
        XCTAssertEqual(settings.approved(.claude, in: [c, b, a]), [b, a, c])
        XCTAssertTrue(settings.isActive(a))
        var queried: [String] = []
        func next(_ used: Double?, visited: Set<String> = []) -> Account? {
            queried.removeAll()
            return Handoff.next(from: a, accounts: Handoff.accounts(settings) { _ in [a, c, b] }, visited: visited,
                                explicitLimit: true, rule: settings.switching(.claude)) { account in
                queried.append(account.id)
                return account == b ? used : 10
            }
        }
        XCTAssertEqual(next(95), b)
        XCTAssertEqual(queried, ["b"])
        XCTAssertEqual(next(nil), c)
        XCTAssertEqual(next(100), c)
        XCTAssertEqual(next(95, visited: [b.key]), c)
        XCTAssertNil(next(95, visited: [b.key, c.key]))
        settings.setCustomOrder(false, for: .claude, accounts: group)
        XCTAssertEqual(next(95), c)
        settings.setCustomOrder(true, for: .claude, accounts: group)
        settings.updateSwitching(.claude) { $0.enabled = false }
        XCTAssertNil(next(95))
        settings.updateSwitching(.claude) { $0.enabled = true }
        XCTAssertEqual(next(95), b)
        settings.terminalAccounts?.remove(b.key)
        XCTAssertEqual(next(95), c)
        settings.forgetTerminalAccount(b)
        XCTAssertFalse(settings.switching(.claude).order.contains(b.key))
        settings.allowSharing(b)
        XCTAssertEqual(settings.approved(.claude, in: group), [a, c, b])
        XCTAssertEqual(next(95), c)
    }

    func testAutoSwitchRequiresOptInAndKeepsSelectedAccounts() throws {
        let old = #"{"names":{},"hidden":[],"menuBar":{},"cursor":[],"seen":{},"terminalAccounts":["claude:a","claude:b"]}"#
        var settings = try JSONDecoder().decode(Settings.self, from: Data(old.utf8))
        func approved() -> [Account] { Handoff.accounts(settings) { _ in [a, b, c] } }
        XCTAssertFalse(Settings().terminalAutoSwitch ?? false)
        XCTAssertTrue(approved().isEmpty)

        settings.terminalAutoSwitch = true
        settings = try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(settings))
        XCTAssertEqual(approved(), [a, b])
        settings.terminalAutoSwitch = false
        settings = try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(settings))
        XCTAssertTrue(approved().isEmpty)
        XCTAssertEqual(settings.terminalAccounts, [a.key, b.key])

        settings.terminalAutoSwitch = true
        XCTAssertEqual(approved(), [a, b])
        settings.terminalAccounts = [a.key]
        XCTAssertTrue(approved().isEmpty)
    }

    func testManualChoiceIsPerToolAndIndependentOfSessionSharing() throws {
        let codex = Account(provider: .codex, id: "b", label: "B", home: "/codex", isCurrent: false)
        let desktop = Account(provider: .claude, id: "desktop", label: "App", isCurrent: true, isDesktop: true)
        let cursor = Account(provider: .cursor, id: "b", label: "B", home: "/cursor", isCurrent: false)
        var settings = Settings()
        func launch(_ provider: Provider) -> Handoff.Launch? {
            Handoff.launch(provider, settings) { _ in [desktop, a, b, c, codex] }
        }
        settings.selectTerminalAccount(desktop)
        settings.selectTerminalAccount(cursor)
        XCTAssertNil(settings.terminalDefaults)
        XCTAssertEqual(launch(.claude), .init())

        settings.selectTerminalAccount(b)
        settings.selectTerminalAccount(codex)
        settings = try JSONDecoder().decode(Settings.self, from: JSONEncoder().encode(settings))
        XCTAssertEqual(launch(.claude), .init(account: b))
        XCTAssertEqual(launch(.codex), .init(account: codex))
        XCTAssertFalse(settings.isActive(a))
        XCTAssertTrue(settings.isActive(b))
        XCTAssertNil(settings.terminalAccounts)
        XCTAssertFalse(settings.terminalAutoSwitch ?? false)

        settings.terminalAutoSwitch = true
        settings.terminalAccounts = [a.key, c.key, codex.key]
        XCTAssertEqual(launch(.claude), .init(account: b))
        XCTAssertEqual(launch(.codex), .init(account: codex))
        settings.terminalAccounts?.insert(b.key)
        XCTAssertEqual(launch(.claude), .init(account: b, managed: true))
        settings.selectTerminalAccount(a)
        XCTAssertEqual(launch(.claude), .init(account: a, managed: true))
        XCTAssertEqual(launch(.codex), .init(account: codex))
        settings.forgetTerminalAccount(codex)
        XCTAssertEqual(launch(.codex), .init())
        XCTAssertEqual(settings.terminalAccounts, [a.key, b.key, c.key])
    }

    func testMissingManualChoiceNeverUsesAnotherSignIn() {
        var settings = Settings()
        settings.selectTerminalAccount(b)
        var desktop = b
        desktop.isDesktop = true
        XCTAssertNil(Handoff.launch(.claude, settings) { _ in [a, desktop] })
        settings.terminalAutoSwitch = true
        settings.terminalAccounts = [a.key, c.key]
        XCTAssertNil(Handoff.launch(.claude, settings) { _ in [a, c] })
        settings.forgetTerminalAccount(c)
        XCTAssertTrue(settings.isActive(b))
        settings.forgetTerminalAccount(b)
        XCTAssertTrue(settings.isActive(a))
    }

    func testOnlyInteractiveDefaultsParticipate() {
        XCTAssertNil(Settings().terminalAccounts)
        XCTAssertTrue(Handoff.eligible(.claude, arguments: [], environment: [:]))
        XCTAssertTrue(Handoff.eligible(.codex, arguments: ["fix the bug"], environment: [:]))
        for args in [["login"], ["auth", "login"], ["-p"], ["exec", "test"], ["--remote", "ws://localhost"]] {
            XCTAssertFalse(Handoff.eligible(.codex, arguments: args, environment: [:]))
        }
        for key in ["ANTHROPIC_API_KEY", "CLAUDE_CONFIG_DIR", "QUOTAKITE_SESSION"] {
            XCTAssertFalse(Handoff.eligible(.claude, arguments: [], environment: [key: "x"]))
        }
        XCTAssertFalse(Handoff.eligible(.codex, arguments: [], environment: ["CODEX_HOME": "/custom"]))
    }

    func testRequiresApprovedSourceAndFreshQuotaWithoutCycles() {
        let other = Account(provider: .codex, id: "d", label: "D", home: "/d", isCurrent: false)
        func next(_ accounts: [Account], visited: Set<String> = [], explicit: Bool = true, current: Double = 90) -> Account? {
            Handoff.next(from: a, accounts: accounts, visited: visited, explicitLimit: explicit) {
                ["a": current, "b": 60, "c": 15, "d": 1][$0.id]
            }
        }
        XCTAssertNil(next([b, c]))
        XCTAssertNil(next([a, other]))
        XCTAssertNil(next([a, b], explicit: false))
        XCTAssertEqual(next([a, b], explicit: false, current: 100), b)
        XCTAssertEqual(next([a, b, c, other]), c)
        XCTAssertEqual(next([a, b, c], visited: [c.key]), b)
        XCTAssertNil(next([a, b, c], visited: [c.key, b.key]))
        for used: Double? in [nil, 100] {
            XCTAssertNil(Handoff.next(from: a, accounts: [a, b], visited: [], explicitLimit: true) { _ in used })
        }
        let now = Date()
        var reading = Reading(windows: [.init(kind: .fiveHour, used: 50), .init(kind: .weekly, used: 100)], at: now)
        XCTAssertEqual(Handoff.usage(reading, now: now), 100)
        reading.windows[1].resetsAt = now
        XCTAssertEqual(Handoff.usage(reading, now: now), 50)
        XCTAssertNil(Handoff.usage(reading, now: now.addingTimeInterval(901)))
    }

    func testOnlyTerminalUsageFailures() {
        let cwd = FileManager.default.currentDirectoryPath
        var hook: JSON = ["hook_event_name": "StopFailure", "error": "rate_limit", "session_id": id,
                          "cwd": cwd, "transcript_path": "/sample.jsonl", "error_details": "429 Too Many Requests"]
        XCTAssertEqual(Handoff.claudeFailure(hook, cwd: cwd)?.explicitLimit, false)
        hook["last_assistant_message"] = "You've hit your session limit"
        XCTAssertEqual(Handoff.claudeFailure(hook, cwd: cwd)?.explicitLimit, true)
        XCTAssertNil(Handoff.claudeFailure(hook, cwd: cwd + "/other"))
        hook["error"] = "server_error"
        XCTAssertNil(Handoff.claudeFailure(hook, cwd: cwd))
        func failed(_ method: String, _ status: String, _ error: String, _ thread: String = "one") -> Bool {
            let turn: JSON = ["status": status, "error": ["codexErrorInfo": error]]
            return Handoff.codexFailure(["method": method, "params": ["threadId": thread, "turn": turn]], thread: "one")
        }
        XCTAssertTrue(failed("turn/completed", "failed", "usageLimitExceeded"))
        XCTAssertFalse(failed("error", "failed", "usageLimitExceeded"))
        XCTAssertFalse(failed("turn/completed", "failed", "usageLimitExceeded", "two"))
        XCTAssertFalse(failed("turn/completed", "interrupted", "usageLimitExceeded"))
        XCTAssertFalse(failed("turn/completed", "failed", "serverOverloaded"))
    }

    func testOnlyResumeFilesInTheSelectedHome() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).path
        defer { try? FileManager.default.removeItem(atPath: root) }
        let claude = Account(provider: .claude, id: "a", label: "", home: root, isCurrent: false)
        let codex = Account(provider: .codex, id: "a", label: "", home: root, isCurrent: false)
        for (account, relative) in [(claude, "/projects/example/"), (codex, "/sessions/2026/01/01/rollout-")] {
            let file = root + relative + id + ".jsonl"
            let point = Handoff.Checkpoint(id: id, path: file)
            XCTAssertFalse(point.valid(for: account))
            writePrivate(Data("{}".utf8), to: file)
            XCTAssertTrue(point.valid(for: account))
            XCTAssertFalse(point.valid(for: b))
            try FileManager.default.removeItem(atPath: file)
            writePrivate(Data("{}".utf8), to: root + "/" + id + ".jsonl")
            try FileManager.default.createSymbolicLink(atPath: file, withDestinationPath: root + "/" + id + ".jsonl")
            XCTAssertFalse(point.valid(for: account))
        }
    }

    func testProfileChangesAreReversibleAndQuoted() throws {
        let binary = "/example user's apps/QuotaKite", text = "export PATH=/bin"
        let block = try ShellIntegration.edit(text, binary: binary, install: true)
        XCTAssertEqual(block, try ShellIntegration.edit(block, binary: binary, install: true))
        XCTAssertEqual(text, try ShellIntegration.edit(block, binary: binary, install: false))
        let suffix = "\n# Personal settings\n"
        XCTAssertEqual(block + suffix, try ShellIntegration.edit(block + suffix, binary: binary, install: true))
        XCTAssertEqual(text + suffix, try ShellIntegration.edit(block + suffix, binary: binary, install: false))
        XCTAssertTrue(block.contains(AccountSetup.quote(binary)))
        XCTAssertThrowsError(try ShellIntegration.edit(block + block, binary: binary, install: false))
        for shell in ["/bin/zsh", "/bin/bash"] {
            XCTAssertEqual(Tool.run(shell, ["-n", "-c", block], timeout: 5)?.status, 0)
        }
    }
}
