import AppKit

/// A separate key window stays open across menu selections and confirmation dialogs.
final class SettingsWindow: NSWindow {
    let settings = SettingsView()
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    init() {
        super.init(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: true)
        isReleasedWhenClosed = false
        acceptsMouseMovedEvents = true
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        let glass = PanelView.glass()
        contentView = glass
        glass.addSubview(settings)
        initialFirstResponder = settings
    }

    func display(_ tab: SettingsTab, rows: [SettingsRow]) {
        settings.display(tab, rows: rows)
        title = settings.title
        let area = (screen ?? NSScreen.main)?.visibleFrame ?? .zero
        let height = min(settings.contentHeight, 590, max(260, area.height - 32))
        let top = frame.maxY
        let y = max(area.minY + 8, min(top - height, area.maxY - height - 8))
        let rect = NSRect(x: frame.minX, y: y, width: SettingsView.width, height: height)
        if frame != rect { setFrame(rect, display: false) }
        settings.frame = NSRect(origin: .zero, size: rect.size)
        if !isVisible { center() }
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.contains(.command), event.charactersIgnoringModifiers == "w" { close(); return true }
        return super.performKeyEquivalent(with: event)
    }
}
