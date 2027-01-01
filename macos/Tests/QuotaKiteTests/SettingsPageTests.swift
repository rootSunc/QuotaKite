import AppKit
import XCTest
@testable import QuotaKite

final class SettingsPageTests: XCTestCase {
    private let work = Account(provider: .claude, id: "work", label: "work@example.com", home: nil, isCurrent: true)
    private let other = Account(provider: .claude, id: "other", label: "me@example.com", home: "/sample", isCurrent: false)
    private let codex = Account(provider: .codex, id: "work", label: "work@example.com", home: nil, isCurrent: true)
    private let cursor = Account(provider: .cursor, id: "work", label: "work@example.com", home: nil, isCurrent: true)
    private var page: SettingsPage {
        SettingsPage(settings: Settings(), accounts: [work, other, codex, cursor], login: false,
                     shells: [("Shell A", true), ("Shell B", false)], connected: false)
    }

    func testGeneralAndIntegrationState() {
        let saved = Language.current
        defer { Language.current = saved }
        var model = page
        Language.current = .en
        XCTAssertEqual(model.rows(.general).map(\.control), [.menu("English"), .toggle(false), .toggle(true), .toggle(true)])
        XCTAssertEqual(model.rows(.integrations).map(\.control), [.command("Connect"), .command("Remove"), .command("Install"), .command("Connect")])
        model.login = nil
        model.settings.countsTokens = false
        model.connected = true
        model.cursorConnected = true
        Language.current = .zh
        XCTAssertEqual(model.rows(.general).map(\.control), [.menu("简体中文"), .toggle(false), .toggle(true)])
        XCTAssertEqual(model.rows(.integrations).map(\.control), [.command("断开"), .command("移除"), .command("安装"), .command("断开")])
        model.outdatedShells = ["Shell A"]
        XCTAssertEqual(model.rows(.integrations)[1].control, .command("更新"))
        model.pluginBusy = true
        XCTAssertEqual(model.rows(.integrations).first?.control, .busy)
    }

    func testAccountIdentityAndSwitchingHints() {
        let saved = Language.current
        defer { Language.current = saved }
        Language.current = .en
        var model = page
        model.settings.hidden.insert(other.key)
        model.settings.names[other.key] = "Personal"
        XCTAssertEqual(model.rows(.accounts)[2], SettingsRow(.account(other), "Claude", "Personal", .menu("Hidden")))
        model.settings.terminalAccounts = [other.key, codex.key, "claude:stale"]
        let rows = model.rows(.terminal)
        XCTAssertEqual(rows.compactMap { row -> Provider? in
            if case .autoSwitch(let provider) = row.action { return provider }; return nil
        }, TerminalAgent.providers)
        XCTAssertEqual(rows[0].control, .menu("Shell A"))
        XCTAssertEqual(rows[1].detail, "Select the default account")
        XCTAssertEqual(rows[2].control, .toggle(false))
        XCTAssertFalse(rows.contains { $0.action == .switchOrder(.claude) })
        XCTAssertEqual(rows[3].control, .check(false))
        XCTAssertEqual(rows[4].control, .check(true))
        XCTAssertEqual(rows[5].detail, "Add another account")
        model.settings.terminalAccounts?.insert(work.key)
        XCTAssertEqual(model.rows(.terminal)[1].detail, "2 accounts selected")
        model.accounts = []
        XCTAssertEqual(model.rows(.accounts).map(\.action), [.add])
        XCTAssertEqual(model.rows(.terminal)[1].detail, "Sign in to the default account")
    }

    func testSwitchOrderRowsAndKeyboardReordering() throws {
        let saved = Language.current
        defer { Language.current = saved }
        Language.current = .en
        var model = page
        model.settings.terminalAccounts = [work.key, other.key]
        model.settings.updateSwitching(.claude) { $0.enabled = true }
        func row(_ action: SettingsAction) -> SettingsRow? { model.rows(.terminal).first { $0.action == action } }
        XCTAssertEqual(row(.autoSwitch(.claude))?.control, .toggle(true))
        XCTAssertEqual(row(.autoSwitch(.codex))?.control, .toggle(false))
        XCTAssertEqual(row(.switchOrder(.claude))?.control, .menu("Most quota left"))
        XCTAssertNil(row(.share(work))?.rank)
        model.settings.setCustomOrder(true, for: .claude, accounts: model.accounts)
        XCTAssertEqual(row(.switchOrder(.claude))?.control, .menu("Custom order"))
        XCTAssertEqual(row(.share(work))?.rank, 1)
        XCTAssertEqual(row(.share(other))?.canMoveDown, false)
        let view = SettingsView(frame: NSRect(x: 0, y: 0, width: SettingsView.width, height: 360))
        view.display(.terminal, rows: model.rows(.terminal))
        view.onAction = { [weak view] action, _ in
            guard case .move(let account, let step) = action else { XCTFail("Expected a move"); return }
            model.settings.move(account, by: step, accounts: model.accounts)
            view?.display(.terminal, rows: model.rows(.terminal))
        }
        func key(_ code: UInt16, _ flags: NSEvent.ModifierFlags = []) throws {
            view.keyDown(with: try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: code)))
        }
        for _ in 0...4 { try key(125) }
        try key(125, .option)
        XCTAssertEqual(row(.share(work))?.rank, 2)
        XCTAssertEqual(row(.share(other))?.rank, 1)
        XCTAssertEqual(row(.share(work))?.detail, "Default")
        try key(126, .option)
        XCTAssertEqual(row(.share(work))?.rank, 1)
        XCTAssertEqual(view.accessibilityChildren()?.count, 7 + model.rows(.terminal).count)
    }

    func testManualChoiceUpdatesPanelDefaultsAndCanBeResetAfterSignOut() {
        let saved = Language.current
        defer { Language.current = saved }
        Language.current = .en
        var model = page
        model.settings.selectTerminalAccount(other)
        let rows = model.rows(.accounts)
        XCTAssertEqual(rows[1].action, .resetTerminal(.claude))
        XCTAssertEqual(rows[1].detail, other.label)
        XCTAssertEqual(rows[2].control, .menu("Panel only"))
        XCTAssertEqual(rows[3].control, .menu("Menu bar"))
        XCTAssertEqual(rows[4].control, .menu("Menu bar"))
        XCTAssertEqual(model.rows(.terminal)[4].detail, "Default")
        XCTAssertEqual(model.rows(.terminal)[4].control, .check(false))
        model.accounts.removeAll { $0 == other }
        Language.current = .zh
        XCTAssertEqual(model.rows(.accounts)[1].detail, "所选账户不可用")
        model.settings.selectTerminalAccount(work)
        XCTAssertEqual(model.rows(.accounts)[1].action, .account(work))
    }

    func testKeyboardFocusScrollsAndResetsBetweenTabs() throws {
        let view = SettingsView(frame: NSRect(x: 0, y: 0, width: SettingsView.width, height: 240))
        var performed: [SettingsAction] = []
        var point = NSPoint.zero
        view.onTab = { [weak view] tab in view?.display(tab, rows: self.page.rows(tab)) }
        view.onAction = { performed.append($0); point = $1 }
        func key(_ code: UInt16) throws {
            let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                       windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: code))
            view.keyDown(with: event)
        }
        try key(124)
        XCTAssertEqual(view.tab, .accounts)
        try key(126)
        try key(36)
        XCTAssertEqual(performed, [.account(cursor)])
        XCTAssertTrue(view.bounds.contains(point))
        try key(124)
        try key(36)
        XCTAssertEqual(performed.count, 1)
        try key(125)
        try key(49)
        XCTAssertEqual(performed.last, .integrations)
        try key(125)
        try key(125)
        try key(49)
        XCTAssertEqual(performed.last, .autoSwitch(.claude))
        XCTAssertEqual(view.accessibilityChildren()?.count, 5 + page.rows(.terminal).count)
    }
}
