import Foundation

enum SettingsTab: String, CaseIterable {
    case general, accounts, terminal, integrations

    var title: String {
        switch self {
        case .general: L("General", "通用")
        case .accounts: L("Accounts", "账户")
        case .terminal: L("Switching", "账户切换")
        case .integrations: L("Integrations", "工具集成")
        }
    }
}

enum SettingsAction: Equatable {
    case language, login, tokens, updates, add, account(Account), resetTerminal(Provider)
    case autoSwitch(Provider), switchOrder(Provider), move(Account, Int), integrations, addAccount(Provider), share(Account)
    case plugin, shell(String), cursorHooks
}

struct SettingsRow: Equatable {
    enum Control: Equatable {
        case toggle(Bool), check(Bool), menu(String), command(String), busy
    }
    let action: SettingsAction
    let title: String
    let detail: String
    let control: Control
    let rank: Int?
    let canMoveDown: Bool

    var compact: Bool {
        switch action {
        case .share, .autoSwitch, .switchOrder: true
        default: false
        }
    }

    init(_ action: SettingsAction, _ title: String, _ detail: String, _ control: Control, rank: Int? = nil, canMoveDown: Bool = false) {
        self.action = action
        self.title = title
        self.detail = detail
        self.control = control
        self.rank = rank
        self.canMoveDown = canMoveDown
    }
}

/// A snapshot of all sign-ins, including accounts hidden from the quota panel.
struct SettingsPage {
    static func orderTitle(_ custom: Bool) -> String {
        custom ? L("Custom order", "自定义顺序") : L("Most quota left", "剩余额度优先")
    }

    var settings: Settings
    var accounts: [Account]
    var login: Bool?
    var shells: [(name: String, installed: Bool)]
    var connected: Bool
    var pluginBusy = false
    var outdatedShells = Set<String>()
    var cursorConnected = false

    func rows(_ tab: SettingsTab) -> [SettingsRow] {
        switch tab {
        case .general:
            var rows = [SettingsRow(.language, L("Language", "语言"), "", .menu(Language.current.name))]
            if let login {
                rows.append(.init(.login, L("Launch at Login", "登录时启动"), "", .toggle(login)))
            }
            rows.append(.init(.tokens, L("Count Token Usage", "统计 Token 用量"),
                              L("Turning this off clears saved totals", "关闭后会清除已保存的用量统计"), .toggle(settings.countsTokens ?? true)))
            rows.append(.init(.updates, L("Check for Updates Automatically", "自动检查更新"),
                              L("Show new versions in the menu bar", "有新版本时在菜单栏提示"), .toggle(settings.checksForUpdates ?? true)))
            return rows
        case .accounts:
            let count = accounts.count
            let summary = count == 0 ? L("No accounts detected", "未检测到账户") :
                L(count == 1 ? "1 account" : "\(count) accounts", "\(count) 个账户")
            var rows = [SettingsRow(.add, L("Add Tool or Account", "添加工具或账户"), "", .menu(summary))]
            for provider in TerminalAgent.providers where settings.terminalDefaults?[provider.rawValue] != nil {
                let active = accounts.first { $0.provider == provider && $0.isTerminalAccount && settings.isActive($0) }
                let detail = active.map(name) ?? L("Selected account unavailable", "所选账户不可用")
                rows.append(.init(.resetTerminal(provider), L("\(provider.name) · New sessions", "\(provider.name) · 新终端会话"),
                                  detail, .command(L("Use CLI Default", "恢复默认账户"))))
            }
            return rows + accounts.map { account in
                let visible = settings.menuBar[account.key] ?? settings.monitors(account)
                let status = settings.hidden.contains(account.key) ? L("Hidden", "已隐藏") :
                    visible ? L("Menu bar", "菜单栏") : L("Panel only", "仅面板")
                return .init(.account(account), account.provider.name, name(account), .menu(status))
            }
        case .terminal:
            let installed = shells.filter(\.installed).map(\.name)
            var rows = [
                SettingsRow(.integrations, L("Shell Integration", "终端集成"), L("Select accounts below, then start a session", "勾选下方账户后启动终端会话"),
                            .menu(installed.isEmpty ? L("Set up", "去安装") : installed.joined(separator: " · ")))
            ]
            let selected = settings.terminalAccounts ?? []
            for provider in TerminalAgent.providers {
                let group = unique(accounts.filter { $0.provider == provider && $0.isTerminalAccount })
                let chosen = settings.approved(provider, in: group)
                let rule = settings.switching(provider)
                let hint: String
                if provider.usesOpenCode && !group.contains(where: settings.isActive) {
                    hint = group.isEmpty ? L("Add API keys for OpenCode", "为 OpenCode 添加 API 密钥") : L("Click Switch in the quota panel", "请在额度面板点“切换”选择密钥")
                }
                else if !group.contains(where: settings.isActive) { hint = L("Sign in to the default account", "请先登录默认账户") }
                else if group.count < 2 { hint = L("Add another account", "请再添加一个账户") }
                else if chosen.isEmpty { hint = L("Select the default and one more", "请选择默认账户和至少一个其他账户") }
                else if !chosen.contains(where: settings.isActive) { hint = L("Select the default account", "请选择默认账户") }
                else if let start = chosen.first(where: settings.isActive), !chosen.contains(where: start.canContinue) { hint = L("Select another account", "请再选择一个账户") }
                else if provider.usesOpenCode { hint = L("Use opencode -m provider/model", "运行 opencode -m 服务/模型") }
                else if provider == .cursor && !cursorConnected { hint = L("Connect Cursor Agent in Integrations", "请在工具集成中连接 Cursor Agent") }
                else { hint = L("\(chosen.count) accounts selected", "已选 \(chosen.count) 个账户") }
                let title = provider.usesOpenCode && provider != .openCodeGo ? "OpenCode · " + provider.name : provider.name
                rows.append(.init(.addAccount(provider), title, hint, .command(L("Add", "添加"))))
                rows.append(.init(.autoSwitch(provider), L("Auto-switch at quota limit", "额度用尽时自动切换"), "", .toggle(rule.enabled)))
                if chosen.count >= 2 {
                    rows.append(.init(.switchOrder(provider), L("Switch order", "切换顺序"), "", .menu(Self.orderTitle(rule.custom))))
                }
                let ranked = rule.custom && chosen.count >= 2
                let displayed = ranked ? chosen + group.filter { !selected.contains($0.key) } : group
                for (index, account) in displayed.enumerated() {
                    rows.append(.init(.share(account), name(account), settings.isActive(account) ? L("Default", "默认") : "",
                                      .check(selected.contains(account.key)), rank: ranked && index < chosen.count ? index + 1 : nil,
                                      canMoveDown: ranked && index + 1 < chosen.count))
                }
            }
            return rows
        case .integrations:
            let toggle = connected ? L("Disconnect", "断开") : L("Connect", "连接")
            return [.init(.plugin, L("Claude Code Live Data", "Claude Code 实时数据"),
                          L("Update quotas after each message", "每条消息后更新 Claude 额度"), pluginBusy ? .busy : .command(toggle))] +
                shells.map { shell in
                    .init(.shell(shell.name), shell.name, L("Switch accounts in the terminal", "在终端中切换账户"),
                          .command(outdatedShells.contains(shell.name) ? L("Update", "更新") : shell.installed ? L("Remove", "移除") : L("Install", "安装")))
                } + [.init(.cursorHooks, "Cursor Agent", L("Detect prompts and quota failures", "识别会话和额度耗尽事件"),
                           .command(cursorConnected ? L("Disconnect", "断开") : L("Connect", "连接")))]
        }
    }

    private func name(_ account: Account) -> String {
        let name = settings.names[account.key] ?? account.label
        return name.isEmpty ? L("Default account", "默认账户") : name
    }
}
