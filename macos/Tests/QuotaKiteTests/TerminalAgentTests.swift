import XCTest
@testable import QuotaKite

final class TerminalAgentTests: XCTestCase {
    let id = "0176445c-c62d-4ed1-b94a-1257f58a0848"

    func testShellUpgradeAndExplicitCredentials() throws {
        let path = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: path) }
        let old = "keep\n# >>> QuotaKite terminal >>>\nold\n# <<< QuotaKite terminal <<<\n"
        try old.write(to: path, atomically: true, encoding: .utf8)
        let shell = ShellIntegration(profile: path.path)
        XCTAssertTrue(shell.needsUpdate)
        let block = try ShellIntegration.edit(old, binary: "/Quota Kite", install: true)
        try block.write(to: path, atomically: true, encoding: .utf8)
        XCTAssertFalse(shell.needsUpdate)
        XCTAssertEqual(try ShellIntegration.edit(block, binary: "/Quota Kite", install: false), "keep")
        for command in ["agent", "cursor-agent", "copilot", "agy", "opencode"] {
            XCTAssertTrue(block.contains("function \(command) {"))
        }
        for (command, provider, override) in [("cursor-agent", Provider.cursor, "CURSOR_AUTH_TOKEN"), ("agent", .cursor, "CURSOR_API_ENDPOINT"),
                                             ("agy", .antigravity, "GEMINI_API_KEY"), ("copilot", .copilot, "GH_TOKEN")] {
            XCTAssertEqual(TerminalAgent.provider(command, []), provider)
            XCTAssertTrue(Handoff.eligible(provider, arguments: [], environment: [:]))
            XCTAssertFalse(Handoff.eligible(provider, arguments: [], environment: [override: "sample"]))
            XCTAssertFalse(Handoff.eligible(provider, arguments: ["login"], environment: [:]))
            XCTAssertFalse(Handoff.eligible(provider, arguments: ["--resume", id], environment: [:]))
        }
        XCTAssertNil(TerminalAgent.provider("grok", []))
    }

    func testTerminalChoicesAndConsent() {
        for provider in [Provider.cursor, .copilot, .antigravity, .kimi, .glm, .openCodeGo] {
            var settings = Settings()
            let suffix = provider == .glm ? "@api.z.ai" : ""
            let a = Account(provider: provider, id: "key-one" + suffix, label: "A", isCurrent: true)
            let b = Account(provider: provider, id: "key-two" + suffix, label: "B", home: provider.usesHome ? "/b" : nil, isCurrent: false)
            let accounts = [a, b]
            func plan() -> Handoff.Launch? { Handoff.launch(provider, settings) { _ in accounts } }
            XCTAssertEqual(plan(), .init())
            if provider.usesOpenCode {
                XCTAssertTrue(settings.monitors(a))
                XCTAssertFalse(settings.isActive(a))
            }
            settings.selectTerminalAccount(b)
            XCTAssertEqual(plan(), .init(account: b))
            settings.terminalAccounts = [a.key, b.key]
            XCTAssertEqual(plan(), .init(account: b, managed: true))
            XCTAssertEqual(Handoff.manualTarget(a.key, from: b, approved: accounts), a)
            XCTAssertTrue(Handoff.accounts(settings) { _ in accounts }.isEmpty)
            settings.terminalAutoSwitch = true
            let approved = Handoff.accounts(settings) { _ in accounts }
            XCTAssertEqual(approved, accounts)
            func next(_ used: Double, visited: Set<String> = []) -> Account? {
                Handoff.next(from: a, accounts: approved, visited: visited, explicitLimit: false) { $0 == a ? used : 10 }
            }
            XCTAssertNil(next(99))
            XCTAssertEqual(next(100), b)
            XCTAssertNil(next(100, visited: [b.key]))
            XCTAssertNil(Handoff.manualTarget(a.key, from: b, approved: [a]))
            XCTAssertNil(Handoff.launch(provider, settings) { _ in [a] })
            settings.forgetTerminalAccount(b)
            XCTAssertEqual(plan(), .init())
        }
    }

    func testOpenCodeModelAndServiceIsolation() {
        for (service, provider) in [("opencode-go", Provider.openCodeGo), ("kimi-code-plan-cn", .kimi), ("kimi-for-coding", .kimi),
                                    ("zai-coding-plan", .glm), ("zhipuai-coding-plan", .glm)] {
            let args = ["-m", service + "/model"]
            XCTAssertEqual(TerminalAgent.provider("opencode", args), provider)
            XCTAssertTrue(Handoff.eligible(provider, arguments: args, environment: [:]))
            XCTAssertFalse(Handoff.eligible(provider, arguments: args, environment: ["OPENCODE_CONFIG_CONTENT": "{}"]))
        }
        for args in [[], ["run"], ["--model", "custom/model"], ["-m", "opencode-go/"], ["-m", "opencode-go/model", "--auto"]] {
            XCTAssertNil(TerminalAgent.provider("opencode", args))
        }
        let a = Account(provider: .glm, id: "key-one@api.z.ai", label: "A", isCurrent: false)
        let b = Account(provider: .glm, id: "key-two@open.bigmodel.cn", label: "B", isCurrent: false)
        XCTAssertNil(Handoff.manualTarget(b.key, from: a, approved: [a, b]))
        XCTAssertNil(Handoff.next(from: a, accounts: [a, b], visited: [], explicitLimit: true) { _ in 5 })
        XCTAssertFalse(Account(provider: .kimi, id: "detected", label: "C", isCurrent: true).isTerminalAccount)
    }

    func testContinuationArgumentsAndPluginManifests() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let point = Handoff.Checkpoint(id: id, path: "")
        for provider in [Provider.copilot, .cursor] {
            let plugin = root.appendingPathComponent(provider.rawValue)
            let launch = try XCTUnwrap(TerminalAgent.arguments(provider, folder: plugin, from: point))
            XCTAssertEqual(Array(launch.prefix(2)), ["--plugin-dir", plugin.path])
            XCTAssertEqual(launch.last, Handoff.prompt)
            XCTAssertTrue(launch.contains(provider == .cursor ? id : "--resume=" + id))
            let hookFile = try Data(contentsOf: plugin.appendingPathComponent("hooks/hooks.json"))
            let hooks = try XCTUnwrap(json(hookFile)?["hooks"] as? JSON)
            XCTAssertNotNil(hooks[provider == .cursor ? "beforeSubmitPrompt" : "userPromptSubmitted"])
            XCTAssertNotNil(hooks[provider == .cursor ? "stop" : "agentStop"])
            if provider == .copilot { XCTAssertNotNil(hooks["errorOccurred"]) }
        }
        let session = Handoff.Checkpoint(id: "ses_d31b21f2cffe8ft1765EHITMOW", path: "")
        XCTAssertEqual(TerminalAgent.arguments(.openCodeGo, folder: root, from: session), ["--session", session.id])
    }

    func testScopedTurnEvents() throws {
        for (start, stop, field) in [("beforeSubmitPrompt", "stop", "conversation_id"), ("userPromptSubmitted", "agentStop", "sessionId"),
                                    ("openCodePrompt", "openCodeIdle", "sessionID")] {
            let session = field == "sessionID" ? "ses_d31b21f2cffe8ft1765EHITMOW" : id
            var data: JSON = [field: session, "generation_id": "turn"]
            if field == "conversation_id" { data["workspace_roots"] = ["/project"] } else { data["cwd"] = "/project" }
            func hook(_ name: String, _ previous: SessionTurn?) -> SessionTurn? {
                SessionTurn.agent(name, event: data, cwd: "/project", previous: previous)
            }
            XCTAssertNil(hook(stop, nil))
            let busy = try XCTUnwrap(hook(start, nil))
            XCTAssertEqual(busy.phase, .working)
            data["generation_id"] = "old"
            XCTAssertEqual(hook(stop, busy), busy)
            data["generation_id"] = "turn"
            let ready = try XCTUnwrap(hook(stop, busy))
            XCTAssertEqual(ready.phase, .ready)
            XCTAssertEqual(ready.token, busy.token)
            XCTAssertNotEqual(hook(start, ready)?.token, ready.token)
            XCTAssertNil(hook("sessionEnd", ready))
            data[field] = "../other"
            XCTAssertNil(hook(start, ready))
        }
    }

    func testAntigravityWaitsForToolsAndValidatesTranscript() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appendingPathComponent(".gemini/antigravity-cli/brain/\(id)/.system_generated/logs/transcript_full.jsonl")
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("sample".utf8).write(to: file)
        var data: JSON = ["conversation_id": id, "cwd": "/project", "transcript_path": file.path, "agent_state": "working"]
        func tick(_ state: SessionTurn?) -> SessionTurn? { SessionTurn.agent("agy", event: data, cwd: "/project", previous: state) }
        let busy = try XCTUnwrap(tick(nil))
        data["agent_state"] = "idle"
        data["task_count"] = 1
        XCTAssertEqual(tick(busy), busy)
        data["task_count"] = 0
        let ready = try XCTUnwrap(tick(busy))
        XCTAssertEqual(ready.phase, .ready)
        XCTAssertEqual(ready.token, busy.token)
        XCTAssertTrue(Handoff.validTranscript(ready.point, home: root.path))
        XCTAssertFalse(Handoff.validTranscript(ready.point, home: "/other"))
        data["pending_input_count"] = 1
        XCTAssertNil(tick(ready))
    }

    func testAutoSwitchUsesTheModelsQuota() throws {
        let now = Date()
        let groups = Reading(windows: [.init(kind: .weekly, group: "Gemini", used: 100),
                                       .init(kind: .fiveHour, group: "Claude/GPT", used: 45)], at: now)
        XCTAssertEqual(Handoff.usage(groups, now: now, provider: .antigravity, model: "gemini-4-neon"), 100)
        XCTAssertEqual(Handoff.usage(groups, now: now, provider: .antigravity, model: "claude-sonnet"), 45)
        XCTAssertEqual(Handoff.usage(groups, now: now, provider: .antigravity, model: "gpt-5"), 45)
        XCTAssertNil(Handoff.usage(groups, now: now, provider: .antigravity, model: "unknown"))
        let glm = Reading(windows: [.init(kind: .monthly, group: "MCP", used: 100), .init(kind: .weekly, used: 30)], at: now)
        XCTAssertEqual(Handoff.usage(glm, now: now, provider: .glm), 30)
        let unlimited = Reading(windows: [.init(kind: .monthly, used: nil)], at: now)
        XCTAssertEqual(Handoff.usage(unlimited, now: now, provider: .copilot), 0)
        XCTAssertNil(Handoff.usage(unlimited, now: now, provider: .glm))

        var data: JSON = ["conversation_id": id, "cwd": "/project", "transcript_path": "/sample",
                          "model": ["id": "gemini-4-neon"], "agent_state": "working"]
        func tick(_ state: SessionTurn?) -> SessionTurn? { SessionTurn.agent("agy", event: data, cwd: "/project", previous: state) }
        let busy = try XCTUnwrap(tick(nil))
        data["agent_state"] = "error"
        XCTAssertEqual(tick(nil)?.phase, .ready)
        let failure = try XCTUnwrap(tick(busy))
        XCTAssertEqual(failure.phase, .limited)
        XCTAssertEqual(failure, tick(failure))
        XCTAssertFalse(failure.point.explicitLimit)
        XCTAssertEqual(failure.point.model, "gemini-4-neon")
        data["tool_confirmation_pending"] = true
        XCTAssertEqual(tick(busy), busy)
    }

    func testCursorConnectionPreservesExistingHooks() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appendingPathComponent("hooks.json")
        let hooks = CursorHooks(path: file.path, binary: "/Quota Kite")
        try hooks.setInstalled(true)
        XCTAssertTrue(hooks.installed)
        try hooks.setInstalled(false)
        XCTAssertFalse(hooks.installed)
        let sample = #"{"version":1,"hooks":{"stop":[{"command":"existing"}]},"other":true}"#
        try Data(sample.utf8).write(to: file)
        try hooks.setInstalled(true)
        try hooks.setInstalled(true)
        let config = try XCTUnwrap(json(Data(contentsOf: file))?["hooks"] as? JSON)
        XCTAssertEqual((config["stop"] as? [JSON])?.count, 2)
        try hooks.setInstalled(false)
        XCTAssertEqual(json(try Data(contentsOf: file)) as NSDictionary?, json(Data(sample.utf8)) as NSDictionary?)
        try Data("invalid".utf8).write(to: file)
        XCTAssertThrowsError(try hooks.setInstalled(true))
        XCTAssertEqual(try Data(contentsOf: file), Data("invalid".utf8))
    }

    func testOnlyFailedCursorTurnRequestsQuotaCheck() throws {
        var data: JSON = ["conversation_id": id, "cwd": "/project", "generation_id": "current"]
        let turn = try XCTUnwrap(SessionTurn.agent("beforeSubmitPrompt", event: data, cwd: "/project", previous: nil))
        func stop(_ status: String) -> SessionTurn? {
            data["status"] = status
            return SessionTurn.agent("stop", event: data, cwd: "/project", previous: turn)
        }
        XCTAssertEqual(stop("aborted")?.phase, .ready)
        XCTAssertEqual(stop("completed")?.phase, .ready)
        XCTAssertEqual(stop("error")?.phase, .limited)
        XCTAssertEqual(stop("error")?.point.explicitLimit, false)
        data["generation_id"] = "old"
        XCTAssertEqual(stop("error"), turn)
    }

    func testCopilotWaitsForTerminalModelFailure() throws {
        var data: JSON = ["sessionId": id, "cwd": "/project", "timestamp": 1798758831212, "errorContext": "tool_execution"]
        let turn = try XCTUnwrap(SessionTurn.agent("userPromptSubmitted", event: data, cwd: "/project", previous: nil))
        func error() -> SessionTurn? { SessionTurn.agent("errorOccurred", event: data, cwd: "/project", previous: turn) }
        XCTAssertEqual(error(), turn)
        data["errorContext"] = "model_call"
        data["recoverable"] = true
        let pending = try XCTUnwrap(error())
        XCTAssertTrue(pending.busy)
        func end(_ fields: JSON, _ suffix: String = "", stamp: String = "2026-12-31T23:13:51.223Z") throws -> SessionTurn {
            let event: JSON = ["type": "session.error", "timestamp": stamp, "data": fields]
            return CopilotFailure.completion(pending, tail: try JSONSerialization.data(withJSONObject: event) + Data(suffix.utf8))
        }
        let quota = ["errorType": "quota", "errorCode": "quota_exceeded"]
        let limited = try end(quota, "\n{\"type\":\"session.usage_checkpoint\"}\n")
        XCTAssertEqual(limited.phase, .limited)
        XCTAssertEqual(limited.token, turn.token)
        XCTAssertTrue(limited.point.explicitLimit)
        XCTAssertEqual(try end(["errorType": "query", "statusCode": 402, "providerErrorCode": "quota_exceeded"]), limited)
        XCTAssertEqual(try end(quota, stamp: "2026-12-31T23:13:51.210Z"), pending)
        XCTAssertEqual(try end(quota, "\n{\"type\":\"assistant.turn_start\"}"), pending)
        XCTAssertEqual(try end(["errorType": "quota", "errorCode": "billing_not_configured"]).phase, .ready)
        XCTAssertEqual(try end(["errorType": "rate_limit", "eligibleForAutoSwitch": true]), pending)
        XCTAssertEqual(try end(["errorType": "authentication"]).phase, .ready)
    }

    func testOpenCodeWaitsForIdleOrBackoff() throws {
        var data: JSON = ["sessionID": "ses_d31b21f2cffe8ft1765EHITMOW", "cwd": "/project"]
        func hook(_ name: String, _ previous: SessionTurn?) -> SessionTurn? {
            SessionTurn.agent(name, event: data, cwd: "/project", previous: previous)
        }
        let turn = try XCTUnwrap(hook("openCodePrompt", nil))
        let retry = try XCTUnwrap(hook("openCodeRetry", turn))
        XCTAssertTrue(retry.busy)
        XCTAssertEqual(retry.phase, .retrying)
        XCTAssertEqual(hook("openCodeBusy", retry), turn)
        data["failure"] = "check"
        XCTAssertEqual(hook("openCodeIdle", retry)?.phase, .limited)
        XCTAssertEqual(hook("openCodeIdle", retry)?.point.explicitLimit, false)
        data["failure"] = "quota"
        let limited = try XCTUnwrap(hook("openCodeIdle", turn))
        XCTAssertTrue(limited.point.explicitLimit)
        data["failure"] = nil
        XCTAssertEqual(hook("openCodeIdle", limited), limited)
        XCTAssertEqual(hook("openCodeIdle", turn)?.phase, .ready)
    }
}
