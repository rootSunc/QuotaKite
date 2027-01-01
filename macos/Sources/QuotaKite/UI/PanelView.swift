import AppKit

/// Shared bitmap rendering, text, icons and accessibility for all panels.
class PanelView: NSView {
    static let width: CGFloat = 360, margin: CGFloat = 16, header: CGFloat = 46

    static func glass() -> NSVisualEffectView {
        let glass = NSVisualEffectView()
        glass.material = .popover
        glass.state = .active
        glass.blendingMode = .behindWindow
        glass.wantsLayer = true
        glass.layer?.cornerRadius = 14
        glass.layer?.cornerCurve = .continuous
        glass.layer?.masksToBounds = true
        return glass
    }

    /// PNG exports supply an opaque background instead of the live popover material.
    var background: NSColor?
    var onMenu: ((NSView, NSPoint) -> Void)?
    private var icons: [Provider: NSImage] = [:]
    var menuButton: NSRect { NSRect(x: Self.width - Self.margin - 22, y: 11, width: 26, height: 24) }

    var contentHeight: CGFloat { Self.header }
    func drawContent() {}

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func rightMouseDown(with event: NSEvent) { onMenu?(self, convert(event.locationInWindow, from: nil)) }

    // MARK: Drawing

    // Render to a bitmap first. GPU drawing in draw(_:) briefly adds about 70 MB of memory.
    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() {
        let scale = window?.backingScaleFactor ?? 2
        layer?.contentsScale = scale
        layer?.contents = render(scale: scale)?.cgImage
    }
    override func viewDidChangeBackingProperties() { super.viewDidChangeBackingProperties(); needsDisplay = true }

    override func viewDidChangeEffectiveAppearance() { super.viewDidChangeEffectiveAppearance(); needsDisplay = true }

    func render(scale: CGFloat) -> NSBitmapImageRep? {
        guard bounds.width > 0, bounds.height > 0,
              let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(bounds.width * scale), pixelsHigh: Int(bounds.height * scale), bitsPerSample: 8, samplesPerPixel: 4,
                                            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)?.retagging(with: .sRGB) else { return nil }
        bitmap.size = bounds.size
        guard let context = NSGraphicsContext(bitmapImageRep: bitmap)?.cgContext else { return nil }
        context.translateBy(x: 0, y: bounds.height)
        context.scaleBy(x: 1, y: -1)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
        // Popover materials can resolve the page background to mid-gray in a bitmap.
        // Match the exported colors and leave a little of the live blur visible.
        let appearance = window?.effectiveAppearance ?? effectiveAppearance
        appearance.performAsCurrentDrawingAppearance { autoreleasepool {
            let dark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            (background ?? NSColor(white: dark ? 0.155 : 0.965, alpha: 0.9)).setFill()
            bounds.fill()
            drawContent()
        } }
        NSGraphicsContext.restoreGraphicsState()
        return bitmap
    }

    // Vibrant secondary and tertiary labels resolve to fixed grays in an offscreen bitmap.
    var secondaryLabel: NSColor { .labelColor.withAlphaComponent(0.64) }
    var detailLabel: NSColor { .labelColor.withAlphaComponent(0.58) }

    func drawMenuButton() { text("•••", menuButton.midX + 9, 15, 11, .bold, secondaryLabel, alignRight: true) }

    /// Blend small colored text toward the label color for contrast.
    func readable(_ color: NSColor) -> NSColor { color.blended(withFraction: 0.5, of: .labelColor.withAlphaComponent(1)) ?? color }

    func symbol(_ name: String, in frame: NSRect, _ size: CGFloat, _ color: NSColor) {
        let style = NSImage.SymbolConfiguration(pointSize: size, weight: .semibold).applying(.init(paletteColors: [color]))
        guard let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(style) else { return }
        let side = image.size
        image.draw(in: NSRect(x: frame.midX - side.width / 2, y: frame.midY - side.height / 2, width: side.width, height: side.height),
                   from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }

    @discardableResult
    func text(_ string: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ weight: NSFont.Weight = .regular, _ color: NSColor = .labelColor,
                      alignRight: Bool = false, max limit: CGFloat = 400) -> CGFloat {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        let line = NSAttributedString(string: string, attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight), .foregroundColor: color, .paragraphStyle: style])
        let natural = line.size(), width = min(ceil(natural.width), limit)
        line.draw(with: NSRect(x: alignRight ? x - width : x, y: y, width: width, height: ceil(natural.height)), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        return width
    }

    /// Use a bundled official icon when we have one. Otherwise take the installed app icon, or draw a letter.
    func icon(_ provider: Provider) -> NSImage {
        if let cached = icons[provider] { return cached }
        let pixels = 44, side = NSRect(x: 0, y: 0, width: 22, height: 22)
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                      colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        bitmap.size = side.size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        if let bundled = NSImage.providerIcon(provider) {
            bundled.draw(in: side)
        } else {
            let names: [Provider: [String]] = [.claude: ["Claude"], .codex: ["Codex"], .cursor: ["Grok Build", "Cursor"], .antigravity: ["Antigravity"],
                                               .windsurf: ["Windsurf"], .kiro: ["Kiro"], .grok: ["Grok"], .openCodeGo: ["OpenCode"]]
            if let app = names[provider]?.map({ "/Applications/\($0).app" }).first(where: { FileManager.default.fileExists(atPath: $0) }) {
                autoreleasepool { NSWorkspace.shared.icon(forFile: app).draw(in: side) }
            } else {
                NSColor(white: 0.42, alpha: 1).setFill()
                NSBezierPath(roundedRect: side.insetBy(dx: 2, dy: 2), xRadius: 4.5, yRadius: 4.5).fill()
                let letter = NSAttributedString(string: String(provider.name.prefix(1)), attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .bold), .foregroundColor: NSColor.white])
                letter.draw(at: NSPoint(x: 11 - letter.size().width / 2, y: 11 - letter.size().height / 2))
            }
        }
        NSGraphicsContext.restoreGraphicsState()
        let image = NSImage(size: side.size)
        image.addRepresentation(bitmap)
        icons[provider] = image
        return image
    }

    // MARK: Accessibility

    private final class Button: NSAccessibilityElement {
        var action: () -> Void = {}
        override func accessibilityPerformPress() -> Bool { action(); return true }
    }

    override func isAccessibilityElement() -> Bool { false }
    func button(_ label: String, _ frame: NSRect, _ action: @escaping () -> Void) -> NSAccessibilityElement {
        let element = Button()
        element.setAccessibilityRole(.button)
        element.setAccessibilityLabel(label)
        element.setAccessibilityParent(self)
        element.setAccessibilityFrameInParentSpace(NSRect(x: frame.minX, y: bounds.height - frame.maxY, width: frame.width, height: frame.height))
        element.action = action
        return element
    }
    func accessibilityMenuButton() -> NSAccessibilityElement {
        button(L("Menu", "菜单"), menuButton) { [weak self] in if let self { onMenu?(self, NSPoint(x: menuButton.minX, y: menuButton.maxY + 4)) } }
    }
}
