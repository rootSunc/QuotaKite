import Foundation

/// Estimated token counts.
struct Tokens: Decodable, Equatable {
    /// Uncached input, cache writes and output.
    var new = 0
    /// Context re-read from the cache. Every request reads it again, so it is most of the total
    var cached = 0
    /// The main number in the UI, counted the same way as the vendors' own sites
    var total: Int { new + cached }

    static func + (a: Tokens, b: Tokens) -> Tokens { Tokens(new: a.new + b.new, cached: a.cached + b.cached) }
}

/// Save daily usage and log offsets together so a restart never counts the same entries twice.
struct TokenStats: Decodable {
    struct Cursor: Decodable {
        var offset: UInt64 = 0
        var modified = Date.distantPast
        /// The last entry identifies repeated requests.
        var at: Date?
        var key: String?
        var tokens = Tokens()
    }

    /// Usage by local date (yyyy-MM-dd) and provider.
    var days: [String: [String: Tokens]] = [:]
    /// Absent in older caches. Saved atomically with the daily totals.
    var gemini: [String: GeminiCheckpoint]?
    /// Track logs by inode so a rename during rotation or archiving preserves the offset.
    var files: [String: Cursor] = [:]

    /// Daily usage from Cursor's official records, and when it was last read. Local logs cover only Grok Bot and aren't kept for long
    var official: [String: Tokens]?
    var officialAt: Date?

    static let span = 30

    /// Each day uses the larger of the local and official totals, so usage in both isn't counted twice
    var merged: [String: [String: Tokens]] {
        var result = days
        for (day, tokens) in official ?? [:] where tokens.total > result[day]?[Provider.cursor.rawValue]?.total ?? 0 { result[day, default: [:]][Provider.cursor.rawValue] = tokens }
        return result
    }

    /// `fetch` returns daily usage since a given time, or nil on failure. Only the last day already read is read again
    mutating func updateOfficial(now: Date = Date(), fetch: (Date) -> [String: Tokens]?) -> Bool {
        let calendar = Calendar(identifier: .gregorian), oldest = calendar.date(byAdding: .day, value: 1 - Self.span, to: now)!
        let since = calendar.startOfDay(for: max(oldest, officialAt?.addingTimeInterval(-86400) ?? .distantPast))
        guard let found = fetch(since) else { return false }
        let kept = (official ?? [:]).filter { $0.key >= Self.day(oldest) && $0.key < Self.day(since) }
        official = kept.merging(found) { $1 }
        officialAt = now
        return true
    }

    static func day(_ date: Date) -> String {
        let parts = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year!, parts.month!, parts.day!)
    }
    /// The local date the given number of days before today.
    static func day(back: Int, now: Date = Date()) -> String { day(Calendar(identifier: .gregorian).date(byAdding: .day, value: -back, to: now)!) }

    /// Merge the separate Grok Bot totals from early builds into Grok / Cursor.
    mutating func mergeGrok() {
        for (day, var values) in days {
            guard let old = values.removeValue(forKey: Provider.grok.rawValue) else { continue }
            values[Provider.cursor.rawValue] = (values[Provider.cursor.rawValue] ?? Tokens()) + old
            days[day] = values
        }
    }

    // MARK: Queries

    /// Sum the requested days including today. A nil provider includes all providers.
    func total(_ provider: Provider? = nil, days count: Int, now: Date = Date()) -> Tokens {
        (0..<count).reduce(Tokens()) { sum, back in
            let day = days[Self.day(back: back, now: now)] ?? [:]
            return sum + (provider.map { day[$0.rawValue] ?? Tokens() } ?? day.values.reduce(Tokens(), +))
        }
    }
    /// Today’s totals include zero for known providers with no activity.
    var today: [Provider: Int] { Dictionary(uniqueKeysWithValues: providers.map { ($0, total($0, days: 1).total) }) }
    var providers: [Provider] { Provider.allCases.filter { provider in days.values.contains { $0[provider.rawValue] != nil } } }
    func firstDay(_ provider: Provider) -> String? { days.filter { $0.value[provider.rawValue] != nil }.keys.min() }

    // MARK: Log scanning

    /// Read new entries and report changes. Discard the result if the scan is cancelled.
    mutating func scan(_ logs: [TokenLog] = tokenLogs, now: Date = Date(), isCancelled: () -> Bool = { false }, progress: (TokenStats) -> Void = { _ in }) -> Bool {
        let calendar = Calendar(identifier: .gregorian)
        let oldest = calendar.startOfDay(for: calendar.date(byAdding: .day, value: 1 - Self.span, to: now)!)
        var found: [(log: TokenLog, path: String, id: String, size: UInt64, modified: Date)] = []
        for log in logs {
            autoreleasepool {
                for path in log.files() {
                    var info = stat()
                    guard stat(path, &info) == 0 else { continue }
                    let modified = Date(timeIntervalSince1970: Double(info.st_mtimespec.tv_sec) + Double(info.st_mtimespec.tv_nsec) / 1e9)
                    let id = String(info.st_ino), size = UInt64(info.st_size)
                    if modified >= oldest, files[id]?.offset != size { found.append((log, path, id, size, modified)) }
                }
            }
        }
        var changed = false, shown = Date()
        for file in found.sorted(by: { $0.modified > $1.modified }) {
            if isCancelled() { return false }
            var cursor = files[file.id] ?? Cursor()
            // After truncation, start over and skip the period already counted.
            let counted = file.size < cursor.offset ? cursor.at : nil
            if file.size < cursor.offset { cursor.offset = 0 }
            let start = cursor.offset
            cursor.modified = file.modified
            cursor.offset = readLines(file.path, from: start, containing: file.log.marker) { line in
                guard let sample = file.log.parse(line), sample.at >= oldest, counted.map({ sample.at > $0 }) ?? true else { return }
                // Repeated entries for one request have cumulative counts. Add only the increase.
                let previous = sample.key == cursor.key ? cursor.tokens : Tokens()
                let added = Tokens(new: max(0, sample.tokens.new - previous.new), cached: max(0, sample.tokens.cached - previous.cached))
                cursor.at = sample.at
                cursor.key = sample.key
                cursor.tokens = Tokens(new: previous.new + added.new, cached: previous.cached + added.cached)
                if added != Tokens() { days[Self.day(sample.at), default: [:]][file.log.provider.rawValue, default: Tokens()] = (days[Self.day(sample.at)]?[file.log.provider.rawValue] ?? Tokens()) + added }
            }
            changed = changed || cursor.offset != start || files[file.id] == nil
            files[file.id] = cursor
            if -shown.timeIntervalSinceNow > 1 { shown = Date(); progress(self) }
        }
        // Drop stale offsets. Rescanning an inactive log skips entries outside the 30-day window.
        let stale = oldest.addingTimeInterval(-5 * 86400)
        if changed { files = files.filter { $0.value.modified >= stale } }
        return changed
    }
}

/// Read complete matching lines from the offset and resume after the last newline. Data is valid only during the callback.
func readLines(_ path: String, from offset: UInt64, containing marker: String, chunk: Int = 1 << 18, longest: Int = 8 << 20, _ body: (Data) -> Void) -> UInt64 {
    let file = open(path, O_RDONLY)
    guard file >= 0 else { return offset }
    defer { close(file) }
    guard lseek(file, off_t(offset), SEEK_SET) >= 0 else { return offset }
    let marker = Array(marker.utf8)
    // Use mmap to avoid retaining about 20 MB in the allocator after large reads.
    func allocate(_ size: Int) -> UnsafeMutableRawPointer? {
        let memory = mmap(nil, size, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0)
        return memory == MAP_FAILED ? nil : memory
    }
    var capacity = chunk * 2
    guard var buffer = allocate(capacity) else { return offset }
    defer { munmap(buffer, capacity) }
    var held = 0, consumed = offset, skipping = false   // Skip the rest of an oversized line.
    while true {
        if held + chunk > capacity {
            guard let bigger = allocate(capacity * 2) else { return consumed }
            bigger.copyMemory(from: buffer, byteCount: held)
            munmap(buffer, capacity)
            buffer = bigger
            capacity *= 2
        }
        let count = read(file, buffer + held, chunk)
        guard count > 0 else { return consumed }
        let end = held + count
        var line = 0, search = held
        while let newline = memchr(buffer + search, 10, end - search) {
            let stop = UnsafeRawPointer(newline) - UnsafeRawPointer(buffer)
            if !skipping, memmem(buffer + line, stop - line, marker, marker.count) != nil { autoreleasepool { body(Data(bytesNoCopy: buffer + line, count: stop - line, deallocator: .none)) } }
            skipping = false
            line = stop + 1
            search = line
        }
        consumed += UInt64(line)
        held = end - line
        if held > longest || (skipping && line == 0) {
            consumed += UInt64(held)
            held = 0
            skipping = true
        } else if line > 0, held > 0 { memmove(buffer, buffer + line, held) }
    }
}
