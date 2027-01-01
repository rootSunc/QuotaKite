import AppKit
import XCTest
@testable import QuotaKite

final class PanelDetailTests: XCTestCase {
    private let now = Calendar(identifier: .gregorian).date(from: DateComponents(year: 2026, month: 12, day: 31, hour: 22, minute: 30, second: 15))!

    func testSwiftPackageLoadsEveryBundledIcon() {
        XCTAssertTrue(NSImage.quotaKiteLogo?.isValid == true)
        for provider in Provider.allCases {
            XCTAssertTrue(NSImage.providerIcon(provider)?.isValid == true, provider.rawValue)
        }
    }

    func testPanelLabelContrastOnBlackAndWhite() throws {
        // Use solid swatches so font smoothing doesn't affect the contrast measurement.
        final class Sample: PanelView {
            var backdrop = NSColor.black

            override func drawContent() {
                secondaryLabel.setFill()
                NSRect(x: 1, y: 0, width: 1, height: 1).fill()
                detailLabel.setFill()
                NSRect(x: 2, y: 0, width: 1, height: 1).fill()
                backdrop.setFill()
                bounds.fill(using: .destinationOver)
            }
        }

        func luminance(_ bitmap: NSBitmapImageRep, at x: Int) -> Double {
            // Read sRGB samples directly. colorAt reports calibrated RGB for a retagged bitmap.
            var pixel = [Int](repeating: 0, count: bitmap.samplesPerPixel)
            bitmap.getPixel(&pixel, atX: x, y: 0)
            func linear(_ value: Int) -> Double {
                let c = Double(value) / 255
                return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * linear(pixel[0]) + 0.7152 * linear(pixel[1]) + 0.0722 * linear(pixel[2])
        }

        let panel = Sample(frame: NSRect(x: 0, y: 0, width: 3, height: 1))
        for appearance in [NSAppearance.Name.vibrantLight, .vibrantDark] {
            panel.appearance = try XCTUnwrap(NSAppearance(named: appearance))
            for backdrop in [NSColor.black, .white] {
                panel.backdrop = backdrop
                let bitmap = try XCTUnwrap(panel.render(scale: 1))
                let background = luminance(bitmap, at: 0)
                for x in 1...2 {
                    let label = luminance(bitmap, at: x)
                    let contrast = (max(label, background) + 0.05) / (min(label, background) + 0.05)
                    XCTAssertGreaterThanOrEqual(contrast, 4.5, "\(appearance.rawValue) on \(backdrop), sample \(x)")
                }
            }
        }
    }

    func testSwitchButtonTargetsOnlyExpandedInactiveCLIAccounts() throws {
        let view = QuotaView()
        var switches: [Account] = []
        view.onSwitch = { switches.append($0) }
        func buttons() throws -> [NSAccessibilityElement] {
            view.frame = NSRect(x: 0, y: 0, width: QuotaView.width, height: view.contentHeight)
            XCTAssertNotNil(view.render(scale: 1))
            return try XCTUnwrap(view.accessibilityChildren() as? [NSAccessibilityElement])
        }
        for provider in [Provider.claude, .codex, .cursor] {
            let current = Account(provider: provider, id: "a", label: "A", isCurrent: true)
            let other = Account(provider: provider, id: "b", label: "B", home: "/b", isCurrent: false)
            let desktop = Account(provider: provider, id: "app", label: "App", isCurrent: false, isDesktop: true)
            view.rows = [current, other, desktop].map { Row(account: $0, name: $0.label, inMenuBar: $0.isCurrent) }
            view.expanded = []
            let folded = try buttons().count
            view.expanded = [provider]
            let expanded = try buttons()
            if provider == .cursor {
                XCTAssertEqual(expanded.count, folded)
                continue
            }
            XCTAssertEqual(expanded.count, folded + 1)
            switches = []
            XCTAssertTrue(try XCTUnwrap(expanded.last).accessibilityPerformPress())
            XCTAssertEqual(switches, [other])
            let point = view.convert(NSPoint(x: 320, y: 153), to: nil)
            view.mouseDown(with: try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseDown, location: point, modifierFlags: [], timestamp: 0,
                                                                  windowNumber: 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            XCTAssertEqual(switches, [other, other])
        }
    }

    func testContinueAndDefaultSwitchUseSeparateTargets() throws {
        for provider in TerminalAgent.providers {
            let view = QuotaView()
            let suffix = provider == .glm ? "@api.z.ai" : ""
            let current = Account(provider: provider, id: "key-a" + suffix, label: "A", isCurrent: true)
            let other = Account(provider: provider, id: "key-b" + suffix, label: "B", home: provider.usesHome ? "/b" : nil, isCurrent: false)
            view.rows = [current, other].map { Row(account: $0, name: $0.label, inMenuBar: $0.isCurrent) }
            view.expanded = [provider]
            var switches: [Account] = [], requests: [[LiveSession.Option]] = []
            view.onSwitch = { switches.append($0) }
            view.onContinue = { options, _, _ in requests.append(options) }
            func option(_ busy: Bool) -> LiveSession.Option {
                let session = LiveSession(token: UUID(), provider: provider, source: current.key,
                                          project: "example", pid: getpid(), busy: busy)
                return .init(session: session, destination: other.key, cancel: false)
            }
            func click(_ x: CGFloat) throws {
                view.frame = NSRect(x: 0, y: 0, width: QuotaView.width, height: view.contentHeight)
                XCTAssertNotNil(view.render(scale: 1))
                let point = view.convert(NSPoint(x: x, y: 153), to: nil)
                view.mouseDown(with: try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseDown, location: point, modifierFlags: [], timestamp: 0,
                                                                      windowNumber: 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            }
            let busy = option(true), idle = option(false)
            view.liveOptions = [busy]
            try click(240)
            XCTAssertTrue(switches.isEmpty)
            XCTAssertEqual(requests, [[busy]])
            try click(320)
            XCTAssertEqual(switches, [other])
            view.liveOptions = [busy, idle]
            try click(240)
            XCTAssertEqual(requests, [[busy], [busy, idle]])
            view.expanded = []
            try click(240)
            XCTAssertEqual(requests.count, 2)
            XCTAssertEqual(switches, [other])
        }
    }

    func testResetInLocalTimeAcrossNewYear() {
        let saved = Language.current
        defer { Language.current = saved }
        let reset = now.addingTimeInterval(25 * 3600 + 7 * 60)
        let window = Window(kind: .weekly, used: 67, resetsAt: reset)
        Language.current = .en
        XCTAssertEqual(window.resetTime(now), "1/1 23:37")
        XCTAssertEqual(window.resetDetail(now), "Weekly · Resets at 2027-01-01 23:37:15 (1d 1h 7m left)")
        XCTAssertEqual(window.resetText(reset.addingTimeInterval(-60)), "1m")
        XCTAssertEqual(window.resetText(reset.addingTimeInterval(-59)), "<1m")
        XCTAssertNil(window.resetDetail(reset))
        XCTAssertEqual(window.resetText(reset), "Refresh due")
        Language.current = .zh
        XCTAssertEqual(window.resetDetail(now), "每周 · 2027-01-01 23:37:15 重置（剩余 1 天 1 时 7 分）")
        XCTAssertEqual(window.resetText(reset.addingTimeInterval(-1)), "<1 分")
        XCTAssertEqual(window.resetText(reset), "待刷新")
    }

    func testNoClockForUnknownUnlimitedOrUnstartedQuota() {
        let later = now.addingTimeInterval(5 * 3600)
        for window in [Window(kind: .fiveHour, used: 25), Window(kind: .fiveHour, used: nil, resetsAt: later),
                       Window(kind: .fiveHour, used: 0, resetsAt: later)] {
            XCTAssertNil(window.resetTime(now))
            XCTAssertNil(window.resetDetail(now))
        }
    }

    func testChartUsesTheSelectedLocalDay() {
        var stats = TokenStats()
        stats.days["2026-12-18"] = ["claude": Tokens(new: 4, cached: 5)]
        stats.days["2026-12-30"] = ["claude": Tokens(new: 12, cached: 30), "codex": Tokens(new: 8, cached: 6)]
        stats.days["2026-12-31"] = ["codex": Tokens()]
        let days = TokenChart(stats, now: now).days
        XCTAssertEqual(days.count, 14)
        XCTAssertEqual(days[0].date, "2026-12-18")
        XCTAssertEqual(days[0].total.total, 9)
        XCTAssertTrue(days[1].amounts.isEmpty)
        XCTAssertEqual(days[12].total, Tokens(new: 20, cached: 36))
        XCTAssertEqual(days[12].amounts["codex"]?.total, 14)
        XCTAssertEqual(days[13].date, "2026-12-31")
        XCTAssertEqual(days[13].amounts["codex"], Tokens())
        XCTAssertNil(days[13].amounts["claude"])
    }

    func testChartHitAreasAndExit() {
        for width: CGFloat in [328, 340] {
            let step = TokenChart.step(width)
            XCTAssertNil(TokenChart.index(at: -1, width: width))
            XCTAssertEqual(TokenChart.index(at: 0, width: width), 0)
            XCTAssertEqual(TokenChart.index(at: step - 3, width: width), 0)
            XCTAssertEqual(TokenChart.index(at: step - 2, width: width), 1)
            XCTAssertEqual(TokenChart.index(at: width - 0.1, width: width), 13)
            XCTAssertNil(TokenChart.index(at: width, width: width))
        }
        let view = TokenView()
        view.hover(at: NSPoint(x: 18, y: 108))
        XCTAssertNil(view.hoveredDay)
        view.stats.days[TokenStats.day(now)] = ["codex": Tokens()]
        view.hover(at: NSPoint(x: 18, y: 108))
        XCTAssertEqual(view.hoveredDay, 0)
        view.hover(at: NSPoint(x: 343, y: 167))
        XCTAssertEqual(view.hoveredDay, 13)
        view.hover(at: NSPoint(x: 343, y: 170))
        XCTAssertNil(view.hoveredDay)
        view.hover(at: NSPoint(x: 20, y: 120))
        view.hover(at: nil)
        XCTAssertNil(view.hoveredDay)
    }
}
