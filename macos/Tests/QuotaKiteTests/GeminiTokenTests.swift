import XCTest
@testable import QuotaKite

final class GeminiTokenTests: XCTestCase {
    private let id = "00000000-0000-4000-8000-000000000001"
    private let now = Calendar(identifier: .gregorian).date(from: DateComponents(year: 2026, month: 12, day: 25, hour: 12))!
    private let iso = ISO8601DateFormatter()
    private var yesterday: Date { now.addingTimeInterval(-86400) }

    private func summary(start: Date? = nil, modified: Date? = nil, steps: Int = 1) -> JSON {
        [id: ["createdTime": iso.string(from: start ?? now), "lastModifiedTime": iso.string(from: modified ?? now),
              "stepCount": steps, "status": "idle", "summary": "private title"]]
    }

    private func reply(_ key: String, model: String = "Gemini Neon (High)", owner: String? = nil, at: Date? = nil) -> JSON {
        var chat: JSON = ["modelDisplayName": model, "systemPrompt": "private text", "customMetadata": ["cascade_id": owner ?? id],
                          "usage": ["responseId": key, "inputTokens": "10", "outputTokens": 5, "thinkingOutputTokens": "3",
                                    "responseOutputTokens": 2, "cacheReadTokens": "100", "cacheWriteTokens": "2"]]
        if let at { chat["chatStartMetadata"] = ["createdAt": iso.string(from: at)] }
        return ["chatModel": chat]
    }

    func testOnlyGeminiAndOnlyOnceAcrossRestarts() throws {
        var stats = TokenStats()
        let first = reply("first-response")
        let entries = [first, reply("other", model: "Claude"), reply("copy", owner: "parent"), first, [:]]
        XCTAssertTrue(stats.updateGemini(summary(), now: now, fetch: { _ in entries }))
        XCTAssertEqual(stats.total(.antigravity, days: 1, now: now), Tokens(new: 17, cached: 100))
        let path = NSTemporaryDirectory() + UUID().uuidString
        defer { try? FileManager.default.removeItem(atPath: path) }
        XCTAssertTrue(stats.save(to: path))
        let stored = try String(contentsOfFile: path, encoding: .utf8)
        for text in [id, "first-response", "private title", "private text", "Gemini Neon"] { XCTAssertFalse(stored.contains(text)) }
        stats = try XCTUnwrap(TokenStats(path: path))
        XCTAssertFalse(stats.updateGemini(summary(), now: now, fetch: { _ in XCTFail("Unchanged"); return nil }))
        let changed = summary(steps: 2)
        XCTAssertFalse(stats.updateGemini(changed, now: now, fetch: { _ in nil }))
        XCTAssertTrue(stats.updateGemini(changed, now: now, fetch: { _ in [self.reply("second"), first] }))
        XCTAssertEqual(stats.total(days: 1, now: now), Tokens(new: 34, cached: 200))
        XCTAssertEqual(stats.providers, [.antigravity])
    }

    func testMultiDayBaselineAndSubsequentDelta() {
        var stats = TokenStats()
        let old = reply("unknown"), dated = reply("dated", at: yesterday)
        XCTAssertTrue(stats.updateGemini(summary(start: yesterday), now: now, fetch: { _ in [old, dated] }))
        XCTAssertEqual(stats.total(days: 1, now: now).total, 0)
        XCTAssertEqual(stats.total(days: 7, now: now).total, 117)
        XCTAssertTrue(stats.updateGemini(summary(start: yesterday, steps: 2), now: now, fetch: { _ in [old, dated, self.reply("new")] }))
        XCTAssertEqual(stats.total(.antigravity, days: 1, now: now).total, 117)
        XCTAssertEqual(stats.total(days: 30, now: now).total, 234)
        XCTAssertEqual(TokenChart(stats, now: now).days.last?.amounts["antigravity"]?.cached, 100)
    }

    func testCancelledOldAndMalformedSummariesDoNotFetch() {
        var stats = TokenStats()
        let skip: (String) -> [JSON]? = { _ in XCTFail("Unexpected fetch"); return nil }
        XCTAssertFalse(stats.updateGemini(summary(), now: now, fetch: skip, isCancelled: { true }))
        XCTAssertFalse(stats.updateGemini(summary(modified: now.addingTimeInterval(-31 * 86400)), now: now, fetch: skip))
        XCTAssertFalse(stats.updateGemini([id: ["stepCount": 2]], now: now, fetch: skip))
        XCTAssertTrue(stats.providers.isEmpty)
    }

    func testRefreshBudgetAndResume() {
        var stats = TokenStats(), many: JSON = [:]
        for _ in 0..<22 { many[UUID().uuidString] = summary()[id] }
        var calls = 0
        let fetch: (String) -> [JSON]? = { owner in calls += 1; return [self.reply(owner, owner: owner)] }
        XCTAssertTrue(stats.updateGemini(many, now: now, fetch: fetch))
        XCTAssertEqual(calls, 20)
        XCTAssertTrue(stats.updateGemini(many, now: now, fetch: fetch))
        XCTAssertEqual(calls, 22)
        XCTAssertEqual(stats.total(days: 1, now: now).total, 22 * 117)
    }
}
