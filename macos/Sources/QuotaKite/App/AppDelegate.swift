import AppKit
import ServiceManagement

final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let scheduler = Scheduler()
    private var updateTimer: Timer?
    private var update: UpdateChecker.Release?
    private var isUpdating = false
    private let tokens = TokenCounter()
    private var item: NSStatusItem!
    private var panel: NSPanel?
    private var settingsWindow: SettingsWindow?
    private var pluginBusy = false
    private var view: PanelView?
    private var glass: NSView?
    private var monitor: Any?
    private var clock: Timer?
    private var sessionClock: Timer?
    private var shown: StatusImage?

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(clicked)
        item.button?.sendAction(on: [.leftMouseDown, .rightMouseDown])
        item.button?.imagePosition = .imageOnly
        updateTitle()
        let logging = CommandLine.arguments.contains("--log")
        scheduler.onChange = { [unowned self] in
            updateTitle()
            layout()
            if logging { Debug.log(scheduler.rows) }
        }
        scheduler.onAccountsChange = { [unowned self] in refreshAccounts() }
        scheduler.onActivity = { [unowned self] in layout() }
        scheduler.start()
        DispatchQueue.global(qos: .utility).async { ClaudePlugin.updateIfNeeded() }
        tokens.onChange = { [unowned self] in
            layout()
            if logging { print("tokens", tokens.isScanning ? "scanning" : "done", TokenStats.day(Date()), tokens.stats.total(days: 1).total) }
        }
        if scheduler.settings.countsTokens ?? true { tokens.start() }
        installEditMenu()
        enableLoginItemOnce()
        checkForUpdate()
        let opensTokens = CommandLine.arguments.contains("--open-tokens")
        if opensTokens || CommandLine.arguments.contains("--open-panel") {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { self.openPanel(); if opensTokens { self.showTokens() } }
        }
    }

    func applicationWillTerminate(_ notification: Notification) { scheduler.flush() }

    /// Menu bar apps need an Edit menu for standard text shortcuts.
    private func installEditMenu() {
        let edit = NSMenu(title: "Edit"), item = NSMenuItem(), main = NSMenu()
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        item.submenu = edit
        main.addItem(item)
        NSApp.mainMenu = main
    }

    /// Register the login item only on first launch from Applications.
    private func enableLoginItemOnce() {
        guard scheduler.settings.loginItemSet == nil, Bundle.main.bundlePath.hasPrefix("/Applications/") else { return }
        do {
            if SMAppService.mainApp.status != .enabled { try SMAppService.mainApp.register() }
            scheduler.settings.loginItemSet = true
        } catch { NSLog("QuotaKite: could not register login item: %@", error.localizedDescription) }   // Retry on the next launch.
    }

    // MARK: Menu bar

    private func updateTitle() {
        guard let button = item.button else { return }
        let status = StatusImage(scheduler.rows, update: update?.version)
        guard status != shown else { return }
        shown = status
        button.image = status.image()
        button.toolTip = status.description
        button.setAccessibilityLabel(status.description)
    }

    @objc private func clicked() {
        if NSApp.currentEvent?.type == .rightMouseDown, let button = item.button {
            closePanel()
            makeMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY + 5), in: button)
        } else if panel != nil { closePanel() } else { openPanel() }
    }

    private func checkForUpdate() {
        updateTimer?.invalidate()
        guard scheduler.settings.checksForUpdates ?? true,
              let current = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String else {
            update = nil
            updateTitle()
            return
        }
        update = UpdateChecker.available(in: scheduler.settings, current: current)
        updateTitle()
        let now = Date(), delay = UpdateChecker.delay(since: scheduler.settings.lastUpdateCheck, now: now)
        let next = now.addingTimeInterval(delay > 0 ? delay : UpdateChecker.interval)
        let timer = Timer(fire: next, interval: 0, repeats: false) { [weak self] _ in self?.checkForUpdate() }
        timer.tolerance = 600
        RunLoop.main.add(timer, forMode: .common)
        updateTimer = timer
        guard delay == 0 else { return }
        // Count attempts, including failed requests, so relaunching cannot trigger a retry.
        scheduler.settings.lastUpdateCheck = now
        DispatchQueue.global(qos: .utility).async {
            guard let release = UpdateChecker.check() else { return }
            DispatchQueue.main.async {
                self.scheduler.settings.latestRelease = release
                self.update = UpdateChecker.available(in: self.scheduler.settings, current: current)
                self.updateTitle()
                if CommandLine.arguments.contains("--log") { print("update", self.update?.version ?? "-") }
            }
        }
    }

    private func installUpdate(_ release: UpdateChecker.Release) {
        guard !isUpdating, update == release else { return }
        guard alert(L("Update to QuotaKite \(release.version)?", "更新到 QuotaKite \(release.version)？"),
                    L("QuotaKite will download the update from GitHub and restart.", "QuotaKite 将从 GitHub 下载更新并重新启动。"),
                    buttons: [L("Update and Restart", "更新并重启"), L("Cancel", "取消")]) else { return }
        isUpdating = true
        Task { @MainActor in
            do {
                try await UpdateInstaller.install(release)
                NSApp.terminate(nil)
            } catch {
                isUpdating = false
                let message = (error as? UpdateInstaller.Failure) == .invalidPackage
                    ? L("The update failed verification. Nothing was installed.", "更新包校验失败，未安装更新。")
                    : L("Try again or download the update from GitHub.", "请重试，或前往 GitHub 手动下载更新。")
                if alert(L("Couldn't Update QuotaKite", "无法更新 QuotaKite"), message,
                         buttons: [L("Open Release Page", "打开发布页"), L("Cancel", "取消")]) {
                    NSWorkspace.shared.open(release.page)
                }
            }
        }
    }

    // MARK: Panel

    private func openPanel(showingTokens: Bool = false) {
        let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.level = .popUpMenu
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        let glass = PanelView.glass()
        panel.contentView = glass

        self.panel = panel
        self.glass = glass
        showingTokens ? showTokens() : showQuotas()
        panel.orderFrontRegardless()

        monitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in self?.closePanel() }
        let clock = Timer(timeInterval: 30, repeats: true) { [weak self] _ in   // Update countdowns and usage.
            self?.view?.needsDisplay = true
            if self?.view is TokenView { self?.tokens.refresh() }
        }
        RunLoop.main.add(clock, forMode: .common)
        self.clock = clock
        sessionClock = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in self?.refreshSessions() }
        scheduler.refresh(.open)
    }

    private func showQuotas() {
        let view = QuotaView()
        view.onRefresh = { [unowned self] in scheduler.refresh(.manual) }
        view.onSwitch = { [unowned self] in switchAccount($0) }
        view.onContinue = { [unowned self] in continueSession($0, at: $2, in: $1) }
        view.onResize = { [unowned self] in layout() }
        view.onTokens = { [unowned self] in showTokens() }
        view.onAdd = { [unowned self] view, point in makeAddMenu().popUp(positioning: nil, at: point, in: view) }
        show(view)
    }

    private func refreshSessions() {
        guard let view = view as? QuotaView else { return }
        let options = LiveSession.Directory().options(settings: scheduler.settings, accounts: scheduler.allAccounts)
        if view.liveOptions != options {
            view.liveOptions = options
            view.needsDisplay = true
        }
    }

    private func continueSession(_ options: [LiveSession.Option], at point: NSPoint, in view: NSView) {
        func perform(_ option: LiveSession.Option) {
            let directory = LiveSession.Directory()
            if !directory.perform(option) {
                alert(L("Session Unavailable", "会话不可用"),
                      L("The turn may have changed. Reopen the quota panel and try again.", "当前轮次可能已改变，请重新打开额度面板再试。"))
            }
            refreshSessions()
        }
        if options.count == 1 { perform(options[0]); return }
        let menu = NSMenu()
        for option in options {
            let source = scheduler.allAccounts.first { $0.key == option.session.source }
            let name = source.map(scheduler.name) ?? ""
            add(menu, name + " · " + option.label) { perform(option) }
        }
        menu.popUp(positioning: nil, at: point, in: view)
    }

    private func showTokens() {
        let view = TokenView()
        view.onBack = { [unowned self] in showQuotas() }
        show(view)
        tokens.refresh()
    }

    private func show(_ view: PanelView) {
        guard let panel, let glass else { return }
        panel.acceptsMouseMovedEvents = view is TokenView
        view.autoresizingMask = [.width, .height]
        view.onMenu = { [unowned self] view, point in makeMenu().popUp(positioning: nil, at: point, in: view) }
        self.view?.removeFromSuperview()
        self.view = view
        glass.addSubview(view)
        layout()
        view.frame = NSRect(origin: .zero, size: panel.frame.size)
    }

    private func closePanel() {
        guard let panel else { return }
        panel.orderOut(nil)
        self.panel = nil
        view = nil
        glass = nil
        clock?.invalidate()
        clock = nil
        sessionClock?.invalidate()
        sessionClock = nil
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { malloc_zone_pressure_relief(nil, 0) }
    }

    private func layout() {
        guard let panel, let view, let button = item.button, let window = button.window, let screen = (window.screen ?? NSScreen.main)?.visibleFrame else { return }
        if let view = view as? QuotaView {
            view.rows = scheduler.rows
            refreshSessions()
            view.isLoaded = scheduler.isLoaded
            view.isRefreshing = scheduler.isRefreshing
            view.showsTokens = tokens.isEnabled
            view.tokensToday = tokens.stats.today
        } else if let view = view as? TokenView {
            view.stats = tokens.stats
            view.isScanning = tokens.isScanning
        }
        let anchor = window.convertToScreen(button.convert(button.bounds, to: nil)), height = view.contentHeight
        let x = min(max(anchor.midX - QuotaView.width / 2, screen.minX + 8), screen.maxX - QuotaView.width - 8)
        let frame = NSRect(x: x, y: anchor.minY - 6 - height, width: QuotaView.width, height: height)
        if panel.frame != frame { panel.setFrame(frame, display: false) }
        view.needsDisplay = true
    }

    // MARK: Menu

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        if isUpdating {
            menu.addItem(NSMenuItem(title: L("Updating QuotaKite…", "正在更新 QuotaKite…"), action: nil, keyEquivalent: ""))
            menu.addItem(.separator())
        } else if let update {
            if update.digest != nil {
                add(menu, L("Update to QuotaKite \(update.version)…", "更新到 QuotaKite \(update.version)…")) { [unowned self] in installUpdate(update) }
            } else {
                add(menu, L("View QuotaKite \(update.version) on GitHub…", "在 GitHub 上查看 QuotaKite \(update.version)…")) { NSWorkspace.shared.open(update.page) }
            }
            menu.addItem(.separator())
        }
        add(menu, L("Refresh Now", "立即刷新")) { [unowned self] in scheduler.refresh(.manual) }
        if tokens.isEnabled {
            add(menu, L("Token Usage", "Token 用量")) { [unowned self] in panel == nil ? openPanel(showingTokens: true) : showTokens() }
        }
        menu.addItem(.separator())

        let addItem = NSMenuItem(title: L("Add Tool or Account", "添加工具或账户"), action: nil, keyEquivalent: "")
        addItem.submenu = makeAddMenu()
        menu.addItem(addItem)

        menu.addItem(.separator())
        add(menu, L("Settings…", "设置…")) { [unowned self] in openSettings() }
        add(menu, L("Quit QuotaKite", "退出 QuotaKite")) { NSApp.terminate(nil) }
        return menu
    }

    // MARK: Settings

    private let shells = [("Zsh", ".zshrc"), ("Bash", ".bashrc")]

    private func openSettings() {
        closePanel()
        if settingsWindow == nil {
            let window = SettingsWindow()
            settingsWindow = window
            window.delegate = self
            window.settings.onTab = { [weak self] in self?.refreshSettings($0) }
            window.settings.onAction = { [weak self] in self?.performSetting($0, at: $1) }
        }
        refreshSettings()
        NSApp.activate(ignoringOtherApps: true)
        settingsWindow?.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) { settingsWindow = nil }
    func windowDidBecomeKey(_ notification: Notification) { refreshSettings() }

    private func refreshAccounts() {
        guard let tab = settingsWindow?.settings.tab, tab == .accounts || tab == .terminal else { return }
        refreshSettings()
    }

    private func refreshSettings(_ target: SettingsTab? = nil) {
        guard let window = settingsWindow else { return }
        let tab = target ?? window.settings.tab
        let login = tab == .general && Bundle.main.bundleIdentifier != nil ? SMAppService.mainApp.status == .enabled : nil
        let installed = tab == .terminal || tab == .integrations
            ? shells.map { ($0.0, ShellIntegration(profile: Paths.home + "/" + $0.1).installed) } : []
        let outdated = Set(shells.compactMap { name, profile in
            tab == .integrations && ShellIntegration(profile: Paths.home + "/" + profile).needsUpdate ? name : nil
        })
        let page = SettingsPage(settings: scheduler.settings, accounts: scheduler.allAccounts, login: login,
                                shells: installed, connected: tab == .integrations && ClaudePlugin.isInstalled, pluginBusy: pluginBusy, outdatedShells: outdated,
                                cursorConnected: (tab == .integrations || tab == .terminal) && CursorHooks().installed)
        window.display(tab, rows: page.rows(tab))
    }

    private func performSetting(_ action: SettingsAction, at point: NSPoint) {
        guard let view = settingsWindow?.settings else { return }
        switch action {
        case .language:
            let menu = NSMenu()
            for language in Language.allCases {
                add(menu, language.name, checked: language == .current) { [unowned self] in setLanguage(language) }
            }
            menu.popUp(positioning: nil, at: point, in: view)
        case .login:
            do {
                if SMAppService.mainApp.status == .enabled { try SMAppService.mainApp.unregister() }
                else { try SMAppService.mainApp.register() }
            } catch { alert(L("Couldn't Change Login Item", "无法更改登录项"), error.localizedDescription) }
        case .tokens:
            let counting = tokens.isEnabled
            scheduler.settings.countsTokens = !counting
            counting ? tokens.stop() : tokens.start()
            if counting, self.view is TokenView { showQuotas() } else { layout() }
        case .updates:
            scheduler.settings.checksForUpdates = !(scheduler.settings.checksForUpdates ?? true)
            checkForUpdate()
        case .add: makeAddMenu().popUp(positioning: nil, at: point, in: view)
        case .account(let account): accountMenu(account).popUp(positioning: nil, at: point, in: view)
        case .resetTerminal(let provider): scheduler.settings.terminalDefaults?[provider.rawValue] = nil
        case .autoSwitch(let provider):
            scheduler.settings.updateSwitching(provider) { $0.enabled.toggle() }
        case .switchOrder(let provider):
            let menu = NSMenu()
            for custom in [false, true] {
                add(menu, SettingsPage.orderTitle(custom), checked: scheduler.settings.switching(provider).custom == custom) { [unowned self] in
                    let accounts = scheduler.allAccounts
                    scheduler.settings.setCustomOrder(custom, for: provider, accounts: accounts)
                    refreshSettings()
                }
            }
            menu.popUp(positioning: nil, at: point, in: view)
        case .move(let account, let offset):
            let accounts = scheduler.allAccounts
            scheduler.settings.move(account, by: offset, accounts: accounts)
        case .integrations: refreshSettings(.integrations); return
        case .addAccount(let provider):
            if provider.usesOpenCode {
                let menu = NSMenu()
                for (name, host) in provider.keyHosts { add(menu, name + "…") { [unowned self] in addKey(provider, name, host) } }
                menu.popUp(positioning: nil, at: point, in: view)
            } else { addAccount(provider) }
        case .share(let account): toggleSharing(account)
        case .plugin: if !pluginBusy { toggleClaudePlugin(ClaudePlugin.isInstalled) }
        case .shell(let shell): toggleShell(shell)
        case .cursorHooks:
            let hooks = CursorHooks(), connected = hooks.installed
            let detail = connected
                ? L("Remove QuotaKite commands from ~/.cursor/hooks.json.", "从 ~/.cursor/hooks.json 移除 QuotaKite 命令。")
                : L("Add commands to ~/.cursor/hooks.json for session switching. QuotaKite only tracks Cursor sessions started through the shell integration.",
                    "在 ~/.cursor/hooks.json 添加会话切换命令。QuotaKite 只跟踪通过终端集成启动的 Cursor 会话。")
            let action = connected ? L("Disconnect", "断开") : L("Connect", "连接")
            guard alert("Cursor Agent", detail, buttons: [action, L("Cancel", "取消")]) else { return }
            do { try hooks.setInstalled(!connected) }
            catch { alert(L("Couldn't Edit Cursor Hooks", "无法编辑 Cursor 钩子"), error.localizedDescription) }
        }
        refreshSettings()
    }

    private func hasShellIntegration(for provider: Provider = .claude) -> Bool {
        shells.contains {
            let integration = ShellIntegration(profile: Paths.home + "/" + $0.1)
            return integration.installed && (provider == .claude || provider == .codex || !integration.needsUpdate)
        }
    }

    private func switchAccount(_ account: Account) {
        guard account.isTerminalAccount, !scheduler.settings.isActive(account),
              scheduler.allAccounts.contains(where: { $0.key == account.key && $0.home == account.home && !$0.isDesktop }) else { return }
        if (!account.provider.usesHome || account.home != nil) && !hasShellIntegration(for: account.provider) {
            if alert(L("Set Up Terminal Switching", "设置终端账户切换"),
                     L("Install or update the integration for your shell and open a new terminal. Then choose the account again.",
                       "请先为使用的 Shell 安装或更新集成，新开终端后再选择账户。"),
                     buttons: [L("Open Integrations", "打开工具集成"), L("Cancel", "取消")]) {
                openSettings()
                refreshSettings(.integrations)
            }
            return
        }
        scheduler.settings.selectTerminalAccount(account)
        refreshAccounts()
    }

    private func toggleShell(_ shell: String) {
        guard let (_, profile) = shells.first(where: { $0.0 == shell }) else { return }
        let integration = ShellIntegration(profile: Paths.home + "/" + profile)
        let update = integration.needsUpdate
        let active = integration.installed && !update
        let action = update ? L("Update", "更新") : active ? L("Remove", "移除") : L("Install", "安装")
        let detail = active
            ? L("Remove the QuotaKite block from ~/\(profile). Removing the last integration resets terminal account choices. Open a new terminal afterward.", "从 ~/\(profile) 移除 QuotaKite 配置，重新打开终端后生效。移除最后一个集成会恢复终端默认账户。")
            : L("Set up \(TerminalAgent.commands.joined(separator: ", ")) in ~/\(profile). Open a new terminal afterward. Auto-Switch is optional.",
                "在 ~/\(profile) 中配置 \(TerminalAgent.commands.joined(separator: "、"))。完成后新开终端，无需开启自动切换。")
        guard alert(shell, detail, buttons: [action, L("Cancel", "取消")]) else { return }
        do {
            try integration.setInstalled(!active)
            if active && !hasShellIntegration() { scheduler.settings.terminalDefaults = nil }
        }
        catch { alert(L("Couldn't Edit Shell Profile", "无法编辑 Shell 配置"), error.localizedDescription) }
    }

    private func toggleSharing(_ account: Account) {
        let provider = account.provider
        if scheduler.settings.terminalAccounts?.contains(account.key) == true {
            scheduler.settings.terminalAccounts?.remove(account.key)
            LiveSession.Directory().cancelRequests(involving: account.key)
        } else {
            let tool = provider.usesOpenCode ? "OpenCode" : provider.name
            guard alert(L("Allow session sharing with \(scheduler.name(account))?", "允许与 \(scheduler.name(account)) 共享会话？"),
                        L("When you continue a session, \(tool) restarts in the same terminal and shares the conversation, code and tool output with the selected account. Unsaved input and running processes may be lost. Only allow accounts authorized for the same data.",
                          "手动或自动接续会话时，\(tool) 会在原终端重启，并与所选账户共享对话、代码和工具输出。未发送的输入和运行中的进程可能丢失。请只选择获准访问相同数据的账户。"),
                        buttons: [L("Allow", "允许"), L("Cancel", "取消")]) else { return }
            scheduler.settings.allowSharing(account)
        }
    }

    /// List detected tools first, then tools that can be added manually.
    private func makeAddMenu() -> NSMenu {
        let menu = NSMenu(), detected = Set(scheduler.allAccounts.map(\.provider))
        func entries(_ provider: Provider) {
            if provider.keyHosts.isEmpty { add(menu, provider.name + "…") { [unowned self] in addAccount(provider) } }
            for (name, host) in provider.keyHosts { add(menu, name + "…") { [unowned self] in addKey(provider, name, host) } }
        }
        Provider.allCases.filter { detected.contains($0) && ($0.canAddAccounts || !$0.keyHosts.isEmpty) }.forEach(entries)
        let missing = Provider.allCases.filter { !detected.contains($0) }
        if !missing.isEmpty {
            if menu.numberOfItems > 0 { menu.addItem(.separator()) }
            menu.addItem(NSMenuItem(title: L("Not Detected on This Mac", "本机未检测到"), action: nil, keyEquivalent: ""))
            missing.forEach(entries)
        }
        return menu
    }

    private func setLanguage(_ language: Language) {
        Language.current = language
        scheduler.settings.language = language
        shown = nil
        updateTitle()
        layout()
        scheduler.refresh(.timer)   // Discovery supplies the localized default account names.
    }

    private func accountMenu(_ account: Account) -> NSMenu {
        let menu = NSMenu(), key = account.key, shown = scheduler.isInMenuBar(account), hidden = scheduler.settings.hidden.contains(key)
        if account.isTerminalAccount {
            add(menu, L("Use for New Terminal Sessions", "用于新的终端会话"), checked: scheduler.settings.isActive(account)) { [unowned self] in
                switchAccount(account)
            }
            menu.addItem(.separator())
        }
        add(menu, L("Show in Menu Bar", "参与菜单栏显示"), checked: shown) { [unowned self] in scheduler.settings.menuBar[key] = !shown }
        add(menu, L("Show in Panel", "在面板中显示"), checked: !hidden) { [unowned self] in
            if hidden { scheduler.settings.hidden.remove(key); scheduler.refresh(.timer) } else { scheduler.settings.hidden.insert(key) }
        }
        add(menu, L("Rename…", "改名…")) { [unowned self] in
            let field = NSTextField(string: scheduler.name(account))
            field.frame = NSRect(x: 0, y: 0, width: 240, height: 24)
            guard alert(L("Account Name", "账户名称"), L("Leave empty to restore the default name.", "留空则恢复默认名称。"), field: field, buttons: [L("OK", "好"), L("Cancel", "取消")]) else { return }
            let name = field.stringValue.trimmingCharacters(in: .whitespaces)
            scheduler.settings.names[key] = name.isEmpty ? nil : name
        }
        let saved = account.provider == .cursor && !account.isCurrent
        if account.home != nil || saved || KeyStore.owns(account) {
            menu.addItem(.separator())
            add(menu, L("Remove…", "移除…")) { [unowned self] in
                guard alert(L("Remove This Account?", "移除这个账户？"), L("This only deletes the sign-in saved by QuotaKite. Sign-ins elsewhere aren't affected.", "只会删除 QuotaKite 保存的这份登录，不影响其他位置的登录。"), buttons: [L("Remove", "移除"), L("Cancel", "取消")]) else { return }
                AccountSetup.remove(account)
                scheduler.settings.forgetTerminalAccount(account)
                if KeyStore.owns(account) {
                    KeyStore.delete(account)
                    scheduler.settings.keys?.removeAll { $0.id == account.id && $0.provider == account.provider }
                }
                if saved { scheduler.settings.cursor.removeAll { $0.id == account.id } }
                scheduler.rewatch()
                scheduler.refresh(.timer)
            }
        }
        return menu
    }

    private func add(_ menu: NSMenu, _ title: String, checked: Bool = false, _ action: @escaping () -> Void) {
        let entry = NSMenuItem(title: title, action: #selector(runAction(_:)), keyEquivalent: "")
        entry.target = self
        entry.representedObject = action
        entry.state = checked ? .on : .off
        menu.addItem(entry)
    }
    @objc private func runAction(_ sender: NSMenuItem) { (sender.representedObject as? () -> Void)?() }

    @discardableResult
    private func alert(_ title: String, _ message: String, field: NSTextField? = nil, buttons: [String] = [L("OK", "好")]) -> Bool {
        closePanel()
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        buttons.forEach { alert.addButton(withTitle: $0) }
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        NSApp.activate(ignoringOtherApps: true)
        return alert.runModal() == .alertFirstButtonReturn
    }

    // MARK: Account setup and Claude plugin

    /// Check an API key with the official service and discard rejected keys.
    private func addKey(_ provider: Provider, _ name: String, _ host: String?) {
        let field = NSSecureTextField(string: "")
        field.frame = NSRect(x: 0, y: 0, width: 300, height: 24)
        field.placeholderString = L("API key", "API 密钥")
        guard alert(L("Add \(name)", "添加 \(name)"), L("If you sign in with the official tool, QuotaKite finds it automatically. Otherwise, paste an API key from your plan. It's stored in your keychain and sent only to the official service.", "用官方工具登录后，QuotaKite 会自动识别。也可以在这里粘贴套餐的 API 密钥：只保存在钥匙串，只发给官方服务。"),
                    field: field, buttons: [L("Add", "添加"), L("Cancel", "取消")]) else { return }
        let key = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard KeyStore.isValid(key) else { alert(L("Invalid Key", "密钥无效"), L("Check that you copied the whole key.", "请检查是否复制完整。")); return }
        let account = Account(provider: provider, id: KeyStore.id(key, host: host), label: name, home: nil, isCurrent: true)
        DispatchQueue.global(qos: .userInitiated).async {
            let saved = KeyStore.save(key, account)
            var problem = saved ? nil : L("Couldn't save the key to your keychain.", "无法把密钥保存到钥匙串。")
            if saved, case .failed(let failure, _) = sources[provider]!.remote(account), failure == .signedOut || failure == .noPlan {
                problem = failure == .signedOut ? L("The service rejected this key.", "服务拒绝了这个密钥。") : failure.text
                KeyStore.delete(account)
            }
            DispatchQueue.main.async {
                if let problem { self.alert(L("Couldn't Add \(name)", "无法添加 \(name)"), problem); return }
                self.scheduler.settings.keys = (self.scheduler.settings.keys ?? []).filter { $0.id != account.id || $0.provider != provider } + [.init(provider: provider, id: account.id, label: name)]
                self.scheduler.refresh(.timer)
            }
        }
    }

    private func addAccount(_ provider: Provider) {
        guard provider.canAddAccounts else {
            if alert(L("\(provider.name) Wasn't Detected", "没有检测到 \(provider.name)"), L("Install the official \(provider.name) app or command-line tool and sign in. QuotaKite finds it automatically within 5 minutes, or when you click ↻.", "请安装官方的 \(provider.name) 应用或命令行工具并登录。QuotaKite 会在 5 分钟内自动识别，点 ↻ 可以立即检测。"), buttons: [L("Open Website", "打开官网"), L("Cancel", "取消")]) {
                NSWorkspace.shared.open(URL(string: provider.website)!)
            }
            return
        }
        guard alert(L("Add \(provider.name) Account", "添加 \(provider.name) 账户"), AccountSetup.explanation(provider), buttons: [L("Sign In in Terminal", "打开终端登录"), L("Cancel", "取消")]) else { return }
        if provider == .cursor {
            guard let saved = CursorSource.saveCurrent() else {
                // Start sign-in directly if this is the first login.
                if CursorSource.currentToken() == nil { AccountSetup.login(provider) } else { alert(L("Couldn't Save the Current Cursor Sign-in", "无法保存当前的 Cursor 登录"), L("Nothing was changed.", "未做任何更改。")) }
                return
            }
            scheduler.settings.cursor.removeAll { $0.id == saved.id }
            scheduler.settings.cursor.append(saved)
        }
        if let problem = AccountSetup.login(provider) { alert(L("Couldn't Start Sign-in", "无法开始登录"), problem); return }
        // Check for new sign-ins while the terminal flow completes.
        for delay in [15.0, 30, 60, 120, 240] {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in self?.scheduler.rewatch(); self?.scheduler.refresh(.timer) }
        }
    }

    private func toggleClaudePlugin(_ connected: Bool) {
        let message = connected
            ? L("This uninstalls the quotakite plugin from Claude Code. Claude quotas will then update only occasionally.", "将从 Claude Code 卸载 quotakite 插件。之后 Claude 额度只能不定时更新。")
            : L("This installs the quotakite plugin in Claude Code. It only writes your 5-hour and weekly usage percentages and reset times to this Mac, plus your account email in desktop app sessions. It doesn't read conversations or change your status line. Takes effect in new sessions.", "将在 Claude Code 中安装 quotakite 插件。它只把 5 小时和每周的已用百分比、重置时间写到本机，桌面版会话还会写入账户邮箱；不读取对话，也不改状态栏设置。新开的会话生效。")
        guard alert(connected ? L("Disconnect Claude Code?", "断开 Claude Code？") : L("Connect Claude Code?", "连接 Claude Code？"), message, buttons: [connected ? L("Disconnect", "断开") : L("Connect", "连接"), L("Cancel", "取消")]) else { return }
        pluginBusy = true
        DispatchQueue.global(qos: .userInitiated).async {
            let problem = connected ? ClaudePlugin.uninstall() : ClaudePlugin.install()
            DispatchQueue.main.async {
                self.pluginBusy = false
                self.refreshSettings()
                if let problem { self.alert(L("Couldn't Finish", "操作没有完成"), problem) }
            }
        }
    }
}
