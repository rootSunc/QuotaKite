import Foundation

/// Native half of the mixed-log rollback test. All responses come from fixtures.
func tokenReplay(_ stage: String, root: String, logs: [TokenLog], now: Date) throws {
    func recorded(_ file: String) throws -> JSON {
        let data = try Data(contentsOf: URL(fileURLWithPath: root + "/" + file))
        return json(data)!
    }
    let seed = stage == "tokens-seed"
    let path = root + "/QuotaKite/tokens.tsv"
    var stats = seed ? TokenStats() : TokenStats(path: path)!
    let day = TokenStats.day(now)
    let summaries = try recorded("gemini/summaries.json")["trajectorySummaries"] as! JSON
    let changed = stats.updateGemini(summaries, now: now, fetch: { id in
        precondition(seed, "Rust changed the revision key")
        return try! recorded("gemini/" + id + ".json")["generatorMetadata"] as? [JSON]
    })
    precondition(changed == seed)
    if seed {
        var days: [String: Tokens] = [:]
        let page = try recorded("cursor/1.json")
        precondition(CursorSource.add(page, to: &days) == 1)
        precondition(stats.updateOfficial(now: now.addingTimeInterval(-3600)) { _ in days })
    } else {
        precondition(stats.official?[day] == Tokens(new: 24, cached: 200))
        precondition(stats.total(.antigravity, days: 1, now: now).total == 234)
        precondition(stats.gemini?.values.first?.replies.count == 2)
    }
    precondition(stats.scan(logs, now: now))
    precondition(stats.files.count == 6)
    precondition(stats.save(to: path))
}
