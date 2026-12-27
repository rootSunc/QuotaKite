import Foundation

/// One usage entry in a log.
struct TokenSample: Equatable {
    var at: Date
    /// Adjacent entries with the same key in one file belong to one request.
    var key: String
    var tokens: Tokens
}

/// A session log format. The background queue discovers files and parses entries.
struct TokenLog {
    var provider: Provider
    /// Only parse lines containing this text.
    var marker: String
    var files: () -> [String]
    var parse: (Data) -> TokenSample?
}

let tokenLogs = [
    TokenLog(provider: .claude, marker: "\"usage\":{", files: { jsonLogs([Paths.home + "/.claude/projects"] + Settings.addedHomes(.claude).map { $0 + "/projects" }) }, parse: claudeTokens),
    TokenLog(provider: .codex, marker: "\"token_count\"", files: { jsonLogs([Paths.home + "/.codex/sessions"] + Settings.addedHomes(.codex).map { $0 + "/sessions" }) }, parse: codexTokens),
    TokenLog(provider: .kimi, marker: "\"usage.record\"", files: { jsonLogs([Paths.home + "/.kimi-code/sessions"]) }, parse: kimiTokens),
    TokenLog(provider: .kimi, marker: "\"StatusUpdate\"", files: { jsonLogs([Paths.home + "/.kimi/sessions"]) }, parse: oldKimiTokens),
    TokenLog(provider: .workBuddy, marker: "\"rawUsage\"", files: { jsonLogs([".workbuddy", ".workbuddy-ai", ".codebuddy"].map { Paths.home + "/\($0)/projects" }) }, parse: buddyTokens),
    TokenLog(provider: .cursor, marker: "Setting token details", files: { ["daemon.log", "daemon.log.1"].map { Paths.home + "/.grok/agent-host-daemon/" + $0 } }, parse: grokTokens),
]

/// Enumerate JSONL files with fts to reduce memory use on large directory trees.
func jsonLogs(_ roots: [String]) -> [String] {
    var paths: [String] = []
    for root in roots {
        guard let name = strdup(resolved(root)) else { continue }
        defer { free(name) }
        var arguments: [UnsafeMutablePointer<CChar>?] = [name, nil]
        guard let tree = fts_open(&arguments, FTS_PHYSICAL | FTS_NOSTAT | FTS_NOCHDIR, nil) else { continue }
        defer { fts_close(tree) }
        while let entry = fts_read(tree) {
            let length = Int(entry.pointee.fts_pathlen), kind = Int32(entry.pointee.fts_info)
            guard kind == FTS_F || kind == FTS_NSOK, length > 6, let path = entry.pointee.fts_path, strcmp(path + length - 6, ".jsonl") == 0 else { continue }
            paths.append(String(cString: path))
        }
    }
    return paths
}

private func count(_ value: Any?) -> Int { max(0, (value as? NSNumber)?.intValue ?? 0) }

/// Parse the leading UTC timestamp to the second. The system parser is slow on large logs.
func logDate(_ text: String?) -> Date? {
    guard let prefix = text.map({ Array($0.utf8.prefix(19)) }), prefix.count == 19, prefix[10] == 84 else { return nil }
    func value(_ range: Range<Int>) -> Int32 { range.reduce(0) { $0 * 10 + Int32(prefix[$1]) - 48 } }
    var parts = tm()
    (parts.tm_year, parts.tm_mon, parts.tm_mday) = (value(0..<4) - 1900, value(5..<7) - 1, value(8..<10))
    (parts.tm_hour, parts.tm_min, parts.tm_sec) = (value(11..<13), value(14..<16), value(17..<19))
    return Date(timeIntervalSince1970: Double(timegm(&parts)))
}

/// Each content block of a reply repeats the usage figures.
func claudeTokens(_ line: Data) -> TokenSample? {
    guard let root = json(line), root["type"] as? String == "assistant", let at = logDate(root["timestamp"] as? String),
          let message = root["message"] as? JSON, let id = message["id"] as? String, let usage = message["usage"] as? JSON else { return nil }
    return TokenSample(at: at, key: id, tokens: Tokens(new: count(usage["input_tokens"]) + count(usage["cache_creation_input_tokens"]) + count(usage["output_tokens"]),
                                                       cached: count(usage["cache_read_input_tokens"])))
}

/// An unchanged cumulative total identifies a duplicate event.
func codexTokens(_ line: Data) -> TokenSample? {
    guard let root = json(line), let at = logDate(root["timestamp"] as? String), let payload = root["payload"] as? JSON, payload["type"] as? String == "token_count",
          let info = payload["info"] as? JSON, let usage = info["last_token_usage"] as? JSON, let total = info["total_token_usage"] as? JSON else { return nil }
    let cached = count(usage["cached_input_tokens"])
    return TokenSample(at: at, key: String(count(total["total_tokens"])), tokens: Tokens(new: max(0, count(usage["input_tokens"]) - cached) + count(usage["output_tokens"]), cached: cached))
}

/// Kimi Code logs one entry per request. Use the timestamp and counts in place of a request ID.
func kimiTokens(_ line: Data) -> TokenSample? {
    guard let root = json(line), root["type"] as? String == "usage.record", let time = number(root["time"]), let usage = root["usage"] as? JSON else { return nil }
    let tokens = Tokens(new: count(usage["inputOther"]) + count(usage["inputCacheCreation"]) + count(usage["output"]), cached: count(usage["inputCacheRead"]))
    return TokenSample(at: Date(timeIntervalSince1970: time / 1000), key: "\(time)/\(tokens.new)/\(tokens.cached)", tokens: tokens)
}

/// Older kimi-cli versions log subagent usage separately. Ignore the wrapped copy in the main log.
func oldKimiTokens(_ line: Data) -> TokenSample? {
    guard let root = json(line), let time = number(root["timestamp"]), let message = root["message"] as? JSON, message["type"] as? String == "StatusUpdate",
          let payload = message["payload"] as? JSON, let usage = payload["token_usage"] as? JSON else { return nil }
    return TokenSample(at: Date(timeIntervalSince1970: time), key: payload["message_id"] as? String ?? "\(time)",
                       tokens: Tokens(new: count(usage["input_other"]) + count(usage["input_cache_creation"]) + count(usage["output"]), cached: count(usage["input_cache_read"])))
}

/// WorkBuddy and CodeBuddy CLI can log a reply and a tool call for the same step. Input includes cached tokens.
func buddyTokens(_ line: Data) -> TokenSample? {
    guard let root = json(line), let time = number(root["timestamp"]), let data = root["providerData"] as? JSON, let usage = data["rawUsage"] as? JSON else { return nil }
    let step = (data["messageId"] as? String).flatMap { id in number(data["stepSeq"]).map { "\(id)/\(Int($0))" } }
    let cached = count(usage["prompt_cache_hit_tokens"])
    return TokenSample(at: Date(timeIntervalSince1970: time / 1000), key: step ?? root["id"] as? String ?? "\(time)",
                       tokens: Tokens(new: max(0, count(usage["prompt_tokens"]) - cached) + count(usage["completion_tokens"]), cached: cached))
}

/// Grok Bot logs each request on one plain-text line.
func grokTokens(_ line: Data) -> TokenSample? {
    let text = String(decoding: line, as: UTF8.self)
    func value(_ name: String) -> Int? {
        text.range(of: " " + name + ": ", options: .backwards).flatMap { Int(text[$0.upperBound...].prefix { $0.isASCII && $0.isNumber }) }
    }
    guard let at = logDate(text), let input = value("inputTokens"), let output = value("outputTokens") else { return nil }
    let cached = value("cacheReadTokens") ?? 0
    return TokenSample(at: at, key: "\(input)/\(output)/\(cached)", tokens: Tokens(new: max(0, input - cached) + output, cached: cached))
}
