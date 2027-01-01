import AppKit

/// The fixed header and scrollable rows share their frames with hit testing and VoiceOver.
final class SettingsView: PanelView {
    private static let top: CGFloat = 106
    private let closeButton = NSRect(x: width - 40, y: 10, width: 26, height: 26)
    private(set) var tab = SettingsTab.general
    private var rows: [SettingsRow] = []
    private var offset: CGFloat = 0
    private var focus: Int?
    private var hover: Int?
    var onTab: (SettingsTab) -> Void = { _ in }
    var onAction: (SettingsAction, NSPoint) -> Void = { _, _ in }
    var title: String { L("QuotaKite Settings", "QuotaKite 设置") }
    override var acceptsFirstResponder: Bool { true }

    private func height(_ row: SettingsRow) -> CGFloat {
        if row.compact { return 34 }
        return row.detail.isEmpty ? 46 : 54
    }

    override var contentHeight: CGFloat { Self.top + rows.reduce(0) { $0 + height($1) } + 8 }
    private var limit: CGFloat { max(0, contentHeight - bounds.height) }
    private var tabs: [NSRect] {
        let w = (Self.width - 2 * Self.margin) / 4
        return SettingsTab.allCases.indices.map { NSRect(x: Self.margin + CGFloat($0) * w, y: 46, width: w, height: 50) }
    }
    private var frames: [NSRect] {
        var y = Self.top - offset
        return rows.map { row in
            defer { y += height(row) }
            return NSRect(x: Self.margin, y: y, width: Self.width - Self.margin * 2, height: height(row))
        }
    }

    func display(_ tab: SettingsTab, rows: [SettingsRow]) {
        if self.tab != tab {
            offset = 0
            focus = nil
            hover = nil
        } else if let focus {
            let action = self.rows[focus].action
            self.focus = rows.firstIndex { $0.action == action }
        }
        self.tab = tab
        self.rows = rows
        needsDisplay = true
        window?.invalidateCursorRects(for: self)
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        offset = min(offset, limit)
    }

    private func fill(_ frame: NSRect, _ radius: CGFloat, _ color: NSColor) {
        color.setFill()
        NSBezierPath(roundedRect: frame, xRadius: radius, yRadius: radius).fill()
    }

    override func drawContent() {
        let accent = NSColor.controlAccentColor
        NSImage.quotaKiteLogo?.draw(in: NSRect(x: 14, y: 12, width: 22, height: 22), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        text(title, 40, 14, 14, .semibold)
        symbol("xmark.circle.fill", in: closeButton, 16, secondaryLabel)
        let symbols = ["slider.horizontal.3", "person.2", "arrow.triangle.2.circlepath", "puzzlepiece.extension"]
        for (index, rect) in tabs.enumerated() {
            let item = SettingsTab.allCases[index], selected = item == tab
            let color = selected ? accent : secondaryLabel
            if selected { fill(rect, 9, accent.withAlphaComponent(0.12)) }
            symbol(symbols[index], in: rect.offsetBy(dx: 0, dy: -9), 15, color)
            let font = NSFont.systemFont(ofSize: 11, weight: .medium)
            let width = (item.title as NSString).size(withAttributes: [.font: font]).width
            text(item.title, round(rect.midX - width / 2), rect.minY + 29, 11, .medium, selected ? readable(accent) : secondaryLabel)
        }

        NSGraphicsContext.saveGraphicsState()
        NSRect(x: 0, y: Self.top, width: bounds.width, height: max(0, bounds.height - Self.top)).clip()
        for (index, rect) in frames.enumerated() where rect.maxY > Self.top && rect.minY < bounds.height {
            let row = rows[index]
            if focus == index || hover == index {
                fill(rect.insetBy(dx: -6, dy: 2), 7, accent.withAlphaComponent(focus == index ? 0.13 : 0.07))
            }
            if row.compact {
                draw(row, in: rect)
                continue
            }
            NSColor.separatorColor.setFill()
            NSRect(x: rect.minX, y: rect.minY, width: rect.width, height: 0.5).fill()
            draw(row, in: rect)
        }
        if limit > 0 {
            let track = bounds.height - Self.top - 12, length = max(24, track * track / (track + limit))
            fill(NSRect(x: bounds.width - 6, y: Self.top + 4 + offset / limit * (track - length), width: 3, height: length), 1.5, NSColor.labelColor.withAlphaComponent(0.25))
        }
        NSGraphicsContext.restoreGraphicsState()
    }

    private func draw(_ row: SettingsRow, in rect: NSRect) {
        let x = rect.minX, y = rect.midY, right = rect.maxX, accent = NSColor.controlAccentColor
        let box = NSRect(x: x, y: y - 12, width: 24, height: 24)
        func tile(_ name: String, _ color: NSColor) {
            fill(box, 6, color.withAlphaComponent(0.14))
            symbol(name, in: box, 13, color)
        }
        func logo(_ provider: Provider) {
            icon(provider).draw(in: box, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        switch row.action {
        case .language: tile("globe", .systemBlue)
        case .login: tile("power", .systemGreen)
        case .tokens: tile("chart.bar.fill", .systemPurple)
        case .updates: tile("arrow.down.circle", .systemOrange)
        case .add: tile("plus", accent)
        case .account(let account): logo(account.provider)
        case .autoSwitch, .switchOrder, .move: break
        case .integrations, .shell: tile("terminal", secondaryLabel)
        case .addAccount(let provider), .resetTerminal(let provider): logo(provider)
        case .plugin: logo(.claude)
        case .cursorHooks: logo(.cursor)
        case .share: break
        }

        var end = right
        switch row.control {
        case .toggle(let on):
            fill(NSRect(x: right - 32, y: y - 10, width: 32, height: 20), 10, on ? accent : NSColor.labelColor.withAlphaComponent(0.24))
            fill(NSRect(x: right - (on ? 18 : 30), y: y - 8, width: 16, height: 16), 8, .white)
            end -= 32
        case .menu(let value):
            symbol("chevron.right", in: NSRect(x: right - 10, y: y - 8, width: 10, height: 16), 10, secondaryLabel)
            end -= 16 + text(value, right - 16, y - 7, 11.5, .regular, secondaryLabel, alignRight: true, max: 150)
        case .command(let label):
            let width = (label as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 12, weight: .medium)]).width
            let w = max(54, ceil(width) + 18)
            fill(NSRect(x: right - w, y: y - 12, width: w, height: 24), 7, accent.withAlphaComponent(0.12))
            text(label, round(right - (w + width) / 2), y - 7.5, 12, .medium, readable(accent))
            end -= w
        case .busy:
            end -= text(L("Working…", "处理中…"), right, y - 7, 11, .regular, secondaryLabel, alignRight: true)
        case .check(let on):
            let check = NSRect(x: right - 17, y: y - 8.5, width: 17, height: 17)
            fill(check, 5, on ? accent : NSColor.labelColor.withAlphaComponent(0.28))
            if on { symbol("checkmark", in: check, 10, .white) }
            else { fill(check.insetBy(dx: 1.5, dy: 1.5), 3.5, .windowBackgroundColor) }
            if let rank = row.rank {
                text(String(rank), x + 20, y - 7, 11, .semibold, secondaryLabel, alignRight: true)
                for step in [-1, 1] {
                    let active = step < 0 ? rank > 1 : row.canMoveDown
                    symbol(step < 0 ? "chevron.up" : "chevron.down", in: moveFrame(rect, step), 11,
                           active ? readable(accent) : .tertiaryLabelColor)
                }
            }
            let space: CGFloat = row.rank == nil ? 0 : 56
            let w = text(row.title, x + 34, y - 8, 12.5, max: rect.width - (row.detail.isEmpty ? 65 : 118) - space)
            if !row.detail.isEmpty { text(row.detail, x + 42 + w, y - 7, 11, .medium, secondaryLabel) }
            return
        }
        let maxWidth = end - x - 42
        if row.compact {
            text(row.title, x + 34, y - 8, 12.5, max: maxWidth)
            return
        }
        text(row.title, x + 34, y - (row.detail.isEmpty ? 8 : 17), 13, .semibold, max: maxWidth)
        if !row.detail.isEmpty { text(row.detail, x + 34, y + 2, 11.5, .regular, secondaryLabel, max: maxWidth) }
    }

    private func moveFrame(_ frame: NSRect, _ step: Int) -> NSRect {
        NSRect(x: frame.maxX - (step < 0 ? 84 : 56), y: frame.minY, width: 28, height: frame.height)
    }

    private func move(_ index: Int, by step: Int) {
        guard rows.indices.contains(index), case .share(let account) = rows[index].action,
              let rank = rows[index].rank, step < 0 ? rank > 1 : rows[index].canMoveDown else { return }
        onAction(.move(account, step), .zero)
        if let target = rows.firstIndex(where: { $0.action == .share(account) }) { reveal(target) }
    }

    private func reveal(_ index: Int) {
        let frame = frames[index]
        scroll(to: offset + min(0, frame.minY - Self.top) + max(0, frame.maxY - bounds.height))
    }

    private func perform(_ index: Int) {
        guard rows.indices.contains(index), rows[index].control != .busy else { return }
        let frame = frames[index]
        onAction(rows[index].action, NSPoint(x: frame.minX + 34, y: min(bounds.height, frame.maxY - 5)))
    }

    override func resetCursorRects() {
        addCursorRect(closeButton, cursor: .pointingHand)
        for tab in tabs { addCursorRect(tab, cursor: .pointingHand) }
        for (index, frame) in frames.enumerated() where rows[index].control != .busy && frame.maxY > Self.top {
            let visible = frame.intersection(NSRect(x: 0, y: Self.top, width: bounds.width, height: max(0, bounds.height - Self.top)))
            if !visible.isEmpty { addCursorRect(visible, cursor: .pointingHand) }
        }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        focus = nil
        if closeButton.contains(point) { window?.close() }
        else if let index = tabs.firstIndex(where: { $0.contains(point) }) { onTab(SettingsTab.allCases[index]) }
        else if point.y < Self.top { window?.performDrag(with: event) }
        else if let index = frames.firstIndex(where: { $0.contains(point) }) {
            if rows[index].rank != nil, let step = [-1, 1].first(where: { moveFrame(frames[index], $0).contains(point) }) {
                move(index, by: step)
            } else { perform(index) }
        }
    }

    private var tracking: NSTrackingArea?
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if tracking == nil {
            let area = NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow], owner: self)
            addTrackingArea(area)
            tracking = area
        }
    }

    override func mouseExited(with event: NSEvent) { hover = nil; needsDisplay = true }
    override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let index = point.y < Self.top ? nil : frames.firstIndex { $0.contains(point) }
        if index != hover { hover = index; needsDisplay = true }
    }

    override func scrollWheel(with event: NSEvent) {
        let delta = event.scrollingDeltaY * (event.hasPreciseScrollingDeltas ? 1 : 14)
        scroll(to: offset - delta)
    }

    private func scroll(to position: CGFloat) {
        offset = min(limit, max(0, position))
        hover = nil
        needsDisplay = true
        window?.invalidateCursorRects(for: self)
    }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 53: window?.close()
        case 123, 124:
            let all = SettingsTab.allCases, i = all.firstIndex(of: tab) ?? 0
            onTab(all[(i + (event.keyCode == 123 ? all.count - 1 : 1)) % all.count])
        case 48, 125, 126:
            guard !rows.isEmpty else { return }
            if event.keyCode != 48, event.modifierFlags.contains(.option), let focus {
                move(focus, by: event.keyCode == 126 ? -1 : 1)
                return
            }
            let up = event.keyCode == 126 || (event.keyCode == 48 && event.modifierFlags.contains(.shift))
            let index = ((focus ?? (up ? 0 : -1)) + (up ? -1 : 1) + rows.count) % rows.count
            focus = index
            reveal(index)
        case 36, 49: if let focus { perform(focus) }
        default: super.keyDown(with: event)
        }
    }

    override func accessibilityChildren() -> [Any]? {
        var items = [button(L("Close", "关闭"), closeButton) { [weak self] in self?.window?.close() }]
        for (item, rect) in zip(SettingsTab.allCases, tabs) {
            let element = button(item.title, rect) { [weak self] in self?.onTab(item) }
            element.setAccessibilitySelected(item == tab)
            items.append(element)
        }
        for (index, rect) in frames.enumerated() {
            let row = rows[index]
            var labels = [row.title, row.detail]
            switch row.action {
            case .autoSwitch(let provider), .switchOrder(let provider): labels.insert(provider.name, at: 0)
            default: break
            }
            if let rank = row.rank { labels.insert(String(rank), at: 0) }
            let element = button(labels.filter { !$0.isEmpty }.joined(separator: ", "), rect) { [weak self] in
                guard let self, self.rows.indices.contains(index), self.rows[index].action == row.action else { return }
                self.scroll(to: self.offset + min(0, rect.minY - Self.top) + max(0, rect.maxY - self.bounds.height))
                self.perform(index)
            }
            switch row.control {
            case .toggle(let on), .check(let on): element.setAccessibilityRole(.checkBox); element.setAccessibilityValue(on)
            case .command(let value), .menu(let value): element.setAccessibilityValue(value)
            case .busy: element.setAccessibilityEnabled(false)
            }
            items.append(element)
            if let rank = row.rank {
                for step in [-1, 1] where step < 0 ? rank > 1 : row.canMoveDown {
                    let label = step < 0 ? L("Move up", "上移") : L("Move down", "下移")
                    items.append(button(label + " " + row.title, moveFrame(rect, step)) { [weak self] in
                        guard let self, self.rows.indices.contains(index), self.rows[index].action == row.action else { return }
                        self.move(index, by: step)
                    })
                }
            }
        }
        return items
    }
}
