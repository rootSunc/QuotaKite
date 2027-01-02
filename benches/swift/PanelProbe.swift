import AppKit

// The production view has different content. This control uses the same native
// widgets, icons, frames and sample values as the Rust panel.
private func reference(_ panel: NSPanel, empty: Bool) {
    let view = panel.contentView!, h = view.bounds.height
    @discardableResult
    func label(_ text: String, _ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ bold: Bool = false) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.frame = NSRect(x: x, y: y, width: width, height: 20)
        field.font = bold ? .boldSystemFont(ofSize: 13) : .systemFont(ofSize: 12)
        view.addSubview(field)
        return field
    }
    func button(_ text: String, _ x: CGFloat, _ y: CGFloat, _ width: CGFloat) {
        let item = NSButton(frame: NSRect(x: x, y: y, width: width, height: 28))
        item.title = text
        item.isBordered = false
        view.addSubview(item)
    }
    label("QuotaKite  ·  Preview", 18, h - 34, 250, true)
    button("Quit", 284, h - 38, 62)
    if empty { label("No accounts", 18, 18, 300); return }
    for (name, y) in [("claude", 182), ("openai", 122)] {
        let image = NSImage(data: try! Data(contentsOf: URL(fileURLWithPath: "shared/ProviderIcons/\(name).png")))!
        image.size = NSSize(width: 22, height: 22)
        let icon = NSImageView(image: image)
        icon.frame = NSRect(x: 18, y: y, width: 22, height: 22)
        view.addSubview(icon)
    }
    button("▸  Claude", 43, 179, 80)
    label("65%", 308, 181, 45, true)
    let detail = label("work@example.com   65%     ·     me@example.com   33%", 22, 155, 330)
    detail.textColor = .secondaryLabelColor
    detail.isHidden = true
    label("Codex", 56, 121, 150, true)
    label("85%", 308, 121, 45, true).textColor = .systemOrange
    label("Token usage  ·  14 days", 18, 78, 310).textColor = .secondaryLabelColor
    for (i, h) in [14, 33, 22, 38, 19, 9, 17, 26, 13, 35, 44, 21, 28, 40].enumerated() {
        let bar = NSBox(frame: NSRect(x: 20 + i * 23, y: 20, width: 19, height: h))
        bar.boxType = .custom
        bar.titlePosition = .noTitle
        bar.borderWidth = 0
        bar.cornerRadius = 3
        bar.fillColor = .controlAccentColor
        view.addSubview(bar)
    }
}

private func samples() -> [Row] {
    func row(_ provider: Provider, _ name: String, _ used: Double, _ current: Bool = true) -> Row {
        let account = Account(provider: provider, id: name, label: name, isCurrent: current)
        let window = Window(kind: .weekly, used: used, resetsAt: Date(timeIntervalSinceNow: 90000))
        return Row(account: account, name: name, inMenuBar: current,
                   reading: Reading(windows: [window], at: Date()), error: nil)
    }
    return [row(.claude, "work@example.com", 65), row(.claude, "me@example.com", 33, false),
            row(.codex, "me@example.com", 85)]
}

func panelProbe(_ args: [String]) {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let current = args.contains("--current"), empty = args.contains("--empty")
    let rows = empty ? [] : samples()
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    if current { item.button?.image = StatusImage(rows).image() }
    else { item.button?.title = empty ? "QK" : "▂▅ 85%" }
    app.finishLaunching()
    print("ready")
    var held: NSPanel?
    while let command = readLine(), command != "exit" {
        if command.hasPrefix("load ") {
            let folder = String(command.dropFirst(5))
            DispatchQueue.global(qos: .utility).async {
                let logs = tokenLogs.prefix(2).map { source in
                    TokenLog(provider: source.provider, marker: source.marker,
                             files: { jsonLogs([folder + "/" + source.provider.rawValue]) }, parse: source.parse)
                }
                while true {
                    autoreleasepool {
                        var stats = TokenStats()
                        _ = stats.scan(logs, now: Date(timeIntervalSince1970: 1798200000))
                    }
                }
            }
            print("loading")
            continue
        }
        autoreleasepool {
            let start = DispatchTime.now().uptimeNanoseconds
            let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 360, height: empty ? 96 : 246),
                                styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: false)
            panel.isReleasedWhenClosed = false
            panel.isFloatingPanel = true
            panel.hasShadow = true
            panel.hidesOnDeactivate = false
            if current {
                let quota = QuotaView()
                quota.rows = rows
                let glass = PanelView.glass()
                panel.setContentSize(NSSize(width: 360, height: quota.contentHeight))
                panel.contentView = glass
                glass.addSubview(quota)
                quota.frame = glass.bounds
                quota.updateLayer()
            } else {
                reference(panel, empty: empty)
            }
            panel.display()
            let elapsed = DispatchTime.now().uptimeNanoseconds - start
            if command == "hold" { held = panel }
            print(elapsed)
        }
    }
    withExtendedLifetime(held) {}
    NSStatusBar.system.removeStatusItem(item)
}
