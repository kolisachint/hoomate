import HoomateCore
import SwiftUI
import UIKit

/// The colours of hoomate v9, light and dark: the same as the desktop's (`theme.rs`). One accent
/// (indigo) and one colour for what waits on the person (amber).
enum Palette {
    static let accent = Color("AccentColor")
    /// The text and icons on the accent.
    static let onAccent = pair(0xFFFFFF, 0x15132E)
    static let bg = pair(0xFDFCFA, 0x18181B)
    static let panel = pair(0xF6F4EF, 0x1D1D21)
    /// The agent's bubble.
    static let surface = pair(0xEFECE5, 0x242429)
    /// The person's bubble, and what is picked.
    static let selection = pair(0xE9E7F6, 0x2D2B45)
    /// Cards, lists and the boxes.
    static let card = pair(0xFFFEFC, 0x1E1E22)
    static let border = pair(0xE4E0D7, 0x303037)
    static let text = pair(0x1C1D20, 0xECECEF)
    static let muted = pair(0x6A6B72, 0x9D9DA7)
    static let faint = pair(0x706F68, 0x93939D)
    static let amber = pair(0xB45309, 0xFBBF24)
    static let amberSoft = pair(0xFEF6E0, 0x2E2310)
    static let amberLine = pair(0xC07A10, 0xE3A33B)
    static let green = pair(0x15803D, 0x4ADE80)
    static let red = pair(0xB91C1C, 0xF87171)

    static func pair(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(
                red: CGFloat((hex >> 16) & 0xFF) / 255,
                green: CGFloat((hex >> 8) & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255,
                alpha: 1)
        })
    }

    /// The colour of a kind of artefact, for its tag.
    static func color(_ kind: FileKind) -> Color {
        switch kind {
        case .document: accent
        case .page: pair(0xC2410C, 0xF59E6B)
        case .table: pair(0x0B6477, 0x66D9E8)
        case .picture: pair(0x2B8A3E, 0x7BD88F)
        case .video: pair(0xA61E4D, 0xF783AC)
        case .other: muted
        }
    }

    static func color(_ mark: StateMark) -> Color {
        switch mark {
        case .working, .inLine, .new: accent
        case .needsYou, .stuck: amberLine
        case .stopped: red
        case .finished: faint
        }
    }

    /// How a running agent is. Only one that does something has the bright color.
    static func color(_ alive: Alive) -> Color {
        switch alive {
        case .working: accent
        case .quiet: muted
        case .stuck: amber
        case .away: faint
        }
    }
}
