import Foundation

/// Reads new log entries every 5 minutes and, when signed in to Cursor, its official records once an hour. Independent of quota queries; use `stats` only on the main thread
final class TokenCounter {
    private(set) var stats = TokenStats()
    private(set) var isEnabled = false
    private(set) var isScanning = false
    var onChange: () -> Void = {}

    private static let path = Paths.support + "/tokens.tsv"
    /// Format of the 0.4.0 trial builds, read once and then deleted
    private static let oldPath = Paths.support + "/tokens.json"
    private let queue = DispatchQueue(label: "quota.tokens", qos: .utility)
    private var saved = TokenStats()   // Access only on the background queue.
    private var askedAt = Date.distantPast   // Last official query, including failed ones. Used only on queue
    private var timer: Timer?
    private var again = false          // Run another scan if a request arrives during this one.
    private let lock = NSLock()
    private var stopped = true
    private var isStopped: Bool {
        get { lock.withLock { stopped } }
        set { lock.withLock { stopped = newValue } }
    }

    func start() {
        guard !isEnabled else { return }
        isEnabled = true
        isStopped = false
        queue.async {
            if let stats = TokenStats(path: Self.path) { self.saved = stats } else if let data = FileManager.default.contents(atPath: Self.oldPath) {
                self.saved = autoreleasepool { try? JSONDecoder().decode(TokenStats.self, from: data) } ?? TokenStats()
                self.saved.mergeGrok()
                if self.saved.save(to: Self.path) { unlink(Self.oldPath) }
            }
            self.publish(self.saved)
        }
        let timer = Timer(timeInterval: 300, repeats: true) { [weak self] _ in self?.refresh() }
        timer.tolerance = 60
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        refresh()
    }

    /// Stop counting and delete saved totals.
    func stop() {
        isEnabled = false
        isStopped = true
        timer?.invalidate()
        timer = nil
        queue.async {
            self.saved = TokenStats()
            unlink(Self.path)
            unlink(Self.oldPath)
            self.publish(self.saved)
        }
    }

    func refresh() {
        guard isEnabled else { return }
        if isScanning { again = true; return }
        isScanning = true
        queue.async {
            var stats = self.saved, lastSave = Date()
            // Save progress during large initial scans so they can resume after a restart.
            let changed = stats.scan(isCancelled: { self.isStopped }, progress: {
                self.publish($0)
                if -lastSave.timeIntervalSinceNow > 15 { self.save($0); lastSave = Date() }
            })
            let geminiChanged = stats.scanGemini(isCancelled: { self.isStopped })
            if changed || geminiChanged { self.save(stats) }
            let now = Date()
            if !self.isStopped, now.timeIntervalSince(max(self.askedAt, stats.officialAt ?? .distantPast)) >= 3600 {
                self.askedAt = now
                if stats.updateOfficial(now: now, fetch: CursorSource.usage) { self.save(stats) }
            }
            let days = self.saved.merged
            malloc_zone_pressure_relief(nil, 0)
            DispatchQueue.main.async {
                self.isScanning = false
                self.stats.days = days
                self.onChange()
                if self.again { self.again = false; self.refresh() }
            }
        }
    }

    private func save(_ stats: TokenStats) {
        guard !isStopped else { return }
        saved = stats
        stats.save(to: Self.path)
    }

    private func publish(_ stats: TokenStats) {
        let days = stats.merged
        DispatchQueue.main.async { self.stats.days = days; self.onChange() }
    }
}
