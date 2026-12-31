import CryptoKit
import Foundation

/// Antigravity returns a whole conversation's generation metadata on every change.
/// Keep only short digests so retries, restarts and reordered replies count once.
struct GeminiCheckpoint: Decodable {
    let day: String
    let revision: String
    let replies: Set<String>
}

private func digest(_ text: String) -> String {
    Data(SHA256.hash(data: Data(text.utf8)).prefix(12)).base64EncodedString()
}

private struct GeminiConversation {
    let id: String
    let key: String
    let revision: String
    let modified: Date
    let day: String
    let singleDay: Bool

    init?(_ id: String, _ summary: JSON) {
        guard UUID(uuidString: id) != nil, let stamp = summary["lastModifiedTime"] as? String,
              let modified = isoDate(stamp) else { return nil }
        self.id = id
        key = digest(id)
        revision = digest([stamp, String(number(summary["stepCount"]) ?? 0), summary["status"] as? String ?? ""].joined(separator: "/"))
        self.modified = modified
        day = TokenStats.day(modified)
        singleDay = isoDate(summary["createdTime"]).map(TokenStats.day) == day
    }
}

extension TokenStats {
    /// Called only on the token counter's background queue.
    mutating func scanGemini(isCancelled: () -> Bool = { false }) -> Bool {
        guard !isCancelled(), let hub = AntigravityHub.connect() else { return false }
        defer { hub.close() }
        guard let summaries = hub.summaries() else { return false }
        let deadline = DispatchTime.now() + .seconds(2)
        return updateGemini(summaries, fetch: hub.generations, isCancelled: { isCancelled() || DispatchTime.now() >= deadline })
    }

    mutating func updateGemini(_ summaries: JSON, now: Date = Date(), fetch: (String) -> [JSON]?,
                               isCancelled: () -> Bool = { false }) -> Bool {
        let oldest = Self.day(back: Self.span - 1, now: now)
        let pending = summaries.compactMap { id, value -> GeminiConversation? in
            guard let summary = value as? JSON, let item = GeminiConversation(id, summary),
                  item.modified <= now, item.day >= oldest, gemini?[item.key]?.revision != item.revision else { return nil }
            return item
        }.sorted { $0.modified > $1.modified }

        var changed = false
        for item in pending.prefix(20) {
            if isCancelled() { break }
            let updated = autoreleasepool { () -> Bool in
                guard let entries = fetch(item.id) else { return false }
                let previous = gemini?[item.key]
                var replies = previous?.replies ?? []
                for entry in entries {
                    guard let model = entry["chatModel"] as? JSON, let sample = Self.geminiReply(model, owner: item.id),
                          replies.insert(sample.id).inserted else { continue }
                    // Older hubs omit per-call times. Baseline a first, multi-day snapshot.
                    guard let day = sample.at.map(Self.day) ?? (item.singleDay || previous != nil ? item.day : nil),
                          day >= oldest, day <= item.day else { continue }
                    let provider = Provider.antigravity.rawValue
                    days[day, default: [:]][provider] = (days[day]?[provider] ?? Tokens()) + sample.tokens
                }
                if gemini == nil { gemini = [:] }
                gemini?[item.key] = GeminiCheckpoint(day: item.day, revision: item.revision, replies: replies)
                return true
            }
            changed = changed || updated
        }
        if changed { gemini = gemini?.filter { $0.value.day >= oldest } }
        return changed
    }

    private static func geminiReply(_ model: JSON, owner: String) -> (id: String, at: Date?, tokens: Tokens)? {
        let meta = model["customMetadata"] as? JSON
        if let source = meta?["cascade_id"] as? String, source != owner { return nil }
        guard let name = model["modelDisplayName"] as? String ?? model["responseModel"] as? String,
              name.lowercased().hasPrefix("gemini"), let usage = model["usage"] as? JSON,
              let id = usage["responseId"] as? String ?? usage["messageId"] as? String ?? meta?["request_id"] as? String,
              !id.isEmpty else { return nil }
        func count(_ field: String) -> Int {
            if let value = usage[field] as? NSNumber, CFGetTypeID(value) == CFBooleanGetTypeID() { return 0 }
            guard let n = number(usage[field]), n > 0, n <= 1_000_000_000 else { return 0 }
            return Int(n)
        }
        // Input excludes cache reads. Output already includes thinking.
        let tokens = Tokens(new: count("inputTokens") + count("outputTokens") + count("cacheWriteTokens"), cached: count("cacheReadTokens"))
        guard tokens.total > 0 else { return nil }
        return (digest(id), isoDate((model["chatStartMetadata"] as? JSON)?["createdAt"]), tokens)
    }
}
