import AppKit

func tint(_ used: Double) -> NSColor { used >= 95 ? .systemRed : used >= 80 ? .systemOrange : .controlAccentColor }

extension Summary.Kind {
    var color: NSColor {
        switch self {
        case .ending: .systemPurple
        case .idle: .systemGreen
        case .problem: .systemGray
        case .high: .systemOrange
        }
    }
}
