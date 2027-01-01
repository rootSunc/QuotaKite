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
    /// Old versions used one switch. Keep its value until the first per-tool edit.
    var terminalAutoSwitch: Bool?
    var terminalRules: [String: SwitchingRule]?
    /// Only explicitly selected accounts can send or receive session history.
    var terminalAccounts: Set<String>?
    /// Start new interactive sessions with this account. Never persist its credentials or path.
    var terminalDefaults: [String: String]?

    func switching(_ provider: Provider) -> SwitchingRule {
        terminalRules?[provider.rawValue] ?? SwitchingRule(enabled: terminalAutoSwitch == true)
    }

    mutating func updateSwitching(_ provider: Provider, _ edit: (inout SwitchingRule) -> Void) {
        guard TerminalAgent.providers.contains(provider) else { return }
        if terminalRules == nil { terminalRules = [:] }
        if terminalAutoSwitch == true {
            for tool in TerminalAgent.providers where terminalRules?[tool.rawValue] == nil {
                terminalRules?[tool.rawValue] = SwitchingRule(enabled: true)
            }
        }
        terminalAutoSwitch = nil
        var rule = switching(provider)
        edit(&rule)
        terminalRules?[provider.rawValue] = rule
    }

    func approved(_ provider: Provider, in accounts: [Account]) -> [Account] {
        let selected = accounts.filter { $0.provider == provider && $0.isTerminalAccount && terminalAccounts?.contains($0.key) == true }
        return switching(provider).ordered(unique(selected))
    }

    mutating func allowSharing(_ account: Account) {
        guard account.isTerminalAccount else { return }
        if terminalAccounts == nil { terminalAccounts = [] }
        terminalAccounts?.insert(account.key)
        let rule = switching(account.provider)
        if rule.custom || !rule.order.isEmpty {
            terminalRules?[account.provider.rawValue]?.appendMissing([account.key])
        }
    }

    mutating func setCustomOrder(_ custom: Bool, for provider: Provider, accounts: [Account]) {
        let keys = approved(provider, in: accounts).map(\.key)
        updateSwitching(provider) { rule in
            rule.custom = custom
            if custom { rule.appendMissing(keys) }
        }
    }

    mutating func move(_ account: Account, by offset: Int, accounts: [Account]) {
        let provider = account.provider
        let keys = approved(provider, in: accounts).map(\.key)
        guard switching(provider).custom, offset == 1 || offset == -1,
              let i = keys.firstIndex(of: account.key), keys.indices.contains(i + offset) else { return }
        updateSwitching(provider) { rule in
            rule.appendMissing(keys)
            if let a = rule.order.firstIndex(of: account.key), let b = rule.order.firstIndex(of: keys[i + offset]) {
                rule.order.swapAt(a, b)
            }
        }
    }

    func isActive(_ account: Account) -> Bool {
        guard account.isTerminalAccount else { return account.isCurrent }
        if let key = terminalDefaults?[account.provider.rawValue] { return account.key == key }
        return !account.provider.usesOpenCode && account.isCurrent
    }

    /// Saved keys are monitored by default even before a CLI key is selected.
    func monitors(_ account: Account) -> Bool {
        (account.provider.usesOpenCode && KeyStore.owns(account) && terminalDefaults?[account.provider.rawValue] == nil) || isActive(account)
    }

    mutating func selectTerminalAccount(_ account: Account) {
        guard account.isTerminalAccount else { return }
        if terminalDefaults == nil { terminalDefaults = [:] }
        terminalDefaults?[account.provider.rawValue] = account.provider.usesHome && account.home == nil ? nil : account.key
    }

    mutating func forgetTerminalAccount(_ account: Account) {
        terminalAccounts?.remove(account.key)
        terminalRules?[account.provider.rawValue]?.order.removeAll { $0 == account.key }
        if terminalDefaults?[account.provider.rawValue] == account.key { terminalDefaults?[account.provider.rawValue] = nil }
    }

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

/// Priority is independent of permission to share a session and of the launch account.
struct SwitchingRule: Codable, Equatable {
    var enabled = false
    var custom = false
    var order: [String] = []

    mutating func appendMissing(_ keys: [String]) {
        var seen = Set<String>()
        order = (order + keys).filter { seen.insert($0).inserted }
    }

    func ordered(_ accounts: [Account]) -> [Account] {
        guard custom else { return accounts }
        func rank(_ account: Account) -> Int { order.firstIndex(of: account.key) ?? order.count }
        return accounts.sorted { rank($0) < rank($1) }
    }
}

/// Last known quota readings for display at launch.
enum Cache {
    private static let path = Paths.support + "/cache.json"
    static func load(from path: String = Cache.path) -> [String: Reading] {
        guard let data = FileManager.default.contents(atPath: path),
              var readings = try? JSONDecoder().decode([String: Reading].self, from: data) else { return [:] }
        // Older versions appended the billing summary to weekly Cursor readings.
        for (key, reading) in readings where key.hasPrefix("cursor:") && reading.windows.map(\.kind) == [.weekly, .monthly] {
            readings[key]?.windows.removeLast()
        }
        return readings
    }
    static func save(_ readings: [String: Reading]) {
        if let data = try? JSONEncoder().encode(readings) { writePrivate(data, to: path) }
    }
}
