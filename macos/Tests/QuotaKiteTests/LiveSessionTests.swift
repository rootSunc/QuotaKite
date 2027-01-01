import XCTest
@testable import QuotaKite

final class LiveSessionTests: XCTestCase {
    let a = Account(provider: .claude, id: "a", label: "A", isCurrent: true)
    let b = Account(provider: .claude, id: "b", label: "B", home: "/b", isCurrent: false)
    let c = Account(provider: .codex, id: "c", label: "C", home: "/c", isCurrent: false)

    func testManualContinuationDoesNotEnableAutoSwitch() {
        var settings = Settings()
        settings.terminalAccounts = [a.key, b.key, c.key]
        let accounts = [a, b, c]
        XCTAssertEqual(Handoff.launch(.claude, settings) { _ in accounts }, .init(account: a, managed: true))
        XCTAssertTrue(Handoff.accounts(settings) { _ in accounts }.isEmpty)
        let approved = Handoff.shared(settings) { _ in accounts }
        XCTAssertEqual(Handoff.manualTarget(b.key, from: a, approved: approved), b)
        XCTAssertEqual(Handoff.manualTarget(a.key, from: b, approved: approved), a)
        XCTAssertNil(Handoff.manualTarget(c.key, from: a, approved: approved))
        XCTAssertNil(Handoff.manualTarget(a.key, from: a, approved: approved))
        XCTAssertNil(Handoff.manualTarget(b.key, from: a, approved: [b]))
        var desktop = b
        desktop.isDesktop = true
        XCTAssertNil(Handoff.manualTarget(b.key, from: a, approved: [a, desktop]))
        settings.terminalAccounts?.remove(b.key)
        XCTAssertFalse(Handoff.launch(.claude, settings) { _ in accounts }!.managed)
    }

    func testClaudeTurnKeepsAddressUntilNextPrompt() throws {
        func hook(_ name: String, _ previous: SessionTurn? = nil, error: String = "") -> SessionTurn? {
            SessionTurn.claude(["hook_event_name": name, "cwd": "/sample", "session_id": "one",
                                "transcript_path": "/one.jsonl", "error": error], cwd: "/sample", previous: previous)
        }
        let busy = try XCTUnwrap(hook("UserPromptSubmit"))
        XCTAssertEqual(busy.phase, .working)
        for event in ["Stop", "Interrupt", "StopFailure"] {
            let ready = try XCTUnwrap(hook(event, busy))
            XCTAssertEqual(ready.phase, .ready)
            XCTAssertEqual(ready.token, busy.token)
            XCTAssertNotEqual(hook("UserPromptSubmit", ready)?.token, ready.token)
        }
        XCTAssertEqual(hook("StopFailure", busy, error: "rate_limit")?.phase, .limited)
        XCTAssertNil(hook("SessionStart", busy))
        XCTAssertEqual(SessionTurn.claude(["hook_event_name": "Stop", "session_id": "old", "cwd": "/sample",
                                           "transcript_path": "/old.jsonl"], cwd: "/sample", previous: busy), busy)
        XCTAssertEqual(SessionTurn.claude(["agent_id": "child"], cwd: "/sample", previous: busy), busy)
    }

    func testCodexTracksOnlyMatchingTurnAndThread() throws {
        let root = Handoff.Checkpoint(id: "one", path: "/one.jsonl")
        func event(_ method: String, _ previous: SessionTurn?, id: String = "turn", thread: String = "one",
                   status: String = "completed", error: String = "") -> SessionTurn? {
            let turn: JSON = ["id": id, "status": status, "error": ["codexErrorInfo": error]]
            return SessionTurn.codex(["method": method, "params": ["threadId": thread, "turn": turn, "status": ["type": "active"]]],
                                     root: root, previous: previous)
        }
        let active = try XCTUnwrap(event("thread/status/changed", nil))
        let busy = try XCTUnwrap(event("turn/started", active))
        XCTAssertEqual(busy.phase, .working)
        XCTAssertEqual(busy.token, active.token)
        XCTAssertEqual(event("turn/started", busy), busy)
        XCTAssertEqual(event("turn/completed", busy, thread: "two"), busy)
        XCTAssertEqual(event("turn/completed", busy, id: "old"), busy)
        for status in ["completed", "interrupted", "failed"] {
            let ready = try XCTUnwrap(event("turn/completed", busy, status: status))
            XCTAssertEqual(ready.phase, .ready)
            XCTAssertEqual(ready.token, busy.token)
            XCTAssertEqual(event("turn/completed", ready, status: status), ready)
            XCTAssertNotEqual(event("turn/started", ready, id: "new")?.token, ready.token)
        }
        XCTAssertEqual(event("turn/completed", busy, status: "failed", error: "usageLimitExceeded")?.phase, .limited)
    }

    func testConcurrentSessionsCancellationAndRemovedTurn() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let directory = LiveSession.Directory(root: root.path)
        var settings = Settings()
        settings.terminalAccounts = [a.key, b.key, c.key]
        let first = LiveSession(token: UUID(), provider: .claude, source: a.key, project: "first", pid: getpid(), busy: true)
        let second = LiveSession(token: UUID(), provider: .claude, source: a.key, project: "second", pid: getpid(), busy: false)
        directory.publish(first)
        directory.publish(second)
        func options() -> [LiveSession.Option] { directory.options(settings: settings, accounts: [a, b, c]) }
        XCTAssertEqual(options().count, 2)
        let option = try XCTUnwrap(options().first { $0.session == first })
        XCTAssertEqual(option.destination, b.key)
        XCTAssertTrue(directory.perform(option))
        XCTAssertFalse(directory.perform(option))
        XCTAssertEqual(directory.requested(first.token), b.key)
        XCTAssertNil(directory.requested(second.token))
        XCTAssertTrue(directory.perform(try XCTUnwrap(options().first(where: \.cancel))))
        XCTAssertNil(directory.requested(first.token))
        XCTAssertTrue(directory.perform(option))
        directory.cancelRequests(involving: c.key)
        XCTAssertEqual(directory.requested(first.token), b.key)
        for key in [a.key, b.key] {
            directory.cancelRequests(involving: key)
            XCTAssertNil(directory.requested(first.token))
            XCTAssertTrue(directory.perform(option))
        }
        directory.remove(first.token)
        XCTAssertNil(directory.requested(first.token))
        XCTAssertFalse(directory.perform(option))
        XCTAssertEqual(options().map(\.session), [second])
        settings.terminalAccounts?.remove(b.key)
        XCTAssertTrue(options().isEmpty)
    }
}
