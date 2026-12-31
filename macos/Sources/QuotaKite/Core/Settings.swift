import Foundation

struct Settings: Codable {
    struct Saved: Codable { var id: String; var label: String }
    struct SavedKey: Codable { var provider: Provider; var id: String; var label: String }
    struct Seen: Codable { var id: String; var since: Date }

    var names: [String: String] = [:]
    var hidden: Set<String> = []
    /// Menu bar overrides default to the active accounts.
    var menuBar: [String: Bool] = [:]
    var cursor: [Saved] = []
    /// Track when each directory switched accounts so older log entries can be ignored.
    var seen: [String: Seen] = [:]
    /// Enable launch at login only once. Older settings omit this field.
    var loginItemSet: Bool?
    /// A nil language defaults to English.
    var language: Language?
    /// Automatic checks are on by default. Keep the last result across restarts.
    var checksForUpdates: Bool?
    var lastUpdateCheck: Date?
    var latestRelease: UpdateChecker.Release?
    /// Token counting is on by default.
    var countsTokens: Bool?
    /// Accounts added by API key. The keys stay in Keychain.
    var keys: [SavedKey]?
    /// Only explicitly selected accounts can send or receive session history.
    var terminalAccounts: Set<String>?

    private static let path = Paths.support + "/settings.json"
    static func load() -> Settings {
        FileManager.default.contents(atPath: path).flatMap { try? JSONDecoder().decode(Settings.self, from: $0) } ?? Settings()
    }
    func save() { if let data = try? JSONEncoder().encode(self) { writePrivate(data, to: Self.path) } }

    /// Account directories created by QuotaKite.
    static func addedHomes(_ provider: Provider) -> [String] {
        let root = Paths.accounts(provider)
        return ((try? FileManager.default.contentsOfDirectory(atPath: root)) ?? [])
            .filter { !$0.hasPrefix(".") }.sorted().map { root + "/" + $0 }
    }
}

/// Last known quota readings for display at launch.
enum Cache {
    private static let path = Paths.support + "/cache.json"
    static func load() -> [String: Reading] {
        FileManager.default.contents(atPath: path).flatMap { try? JSONDecoder().decode([String: Reading].self, from: $0) } ?? [:]
    }
    static func save(_ readings: [String: Reading]) {
        if let data = try? JSONEncoder().encode(readings) { writePrivate(data, to: path) }
    }
}
