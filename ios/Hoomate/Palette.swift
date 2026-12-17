import HoomateCore
import SwiftUI
import UIKit

/// The desktop theme's colours: one accent (indigo) and one needs-you colour (amber).
enum Palette {
    static let accent = Color("AccentColor")
    static let needsYou = Color(red: 0.85, green: 0.47, blue: 0.02)
    static let working = Color(red: 0.31, green: 0.27, blue: 0.90)
    static let stopped = Color(red: 0.86, green: 0.15, blue: 0.15)
    static let done = Color(red: 0.09, green: 0.64, blue: 0.29)
    /// The text and icons on the accent (--on-accent): white in light, the deep navy in dark.
    static let onAccent = dynamic(light: 0xFFFFFF, dark: 0x0F0F23)

    // The prototype's (hoomate v6.2) neutral roles, light and dark, so the phone matches it.
    /// The page: the feed, the task and the composer sit on it.
    static let bg = Color(uiColor: .systemBackground)
    /// Cards on the page: item boxes, task cards, the list groups, tray chips (--panel).
    static let panel = dynamic(light: 0xF7F7F8, dark: 0x1B1B1E)
    /// The agent's grey bubble (--surface).
    static let surface = dynamic(light: 0xF2F2F5, dark: 0x232327)
    /// Your bubble: a light tint of the accent (--you-bg).
    static let youBubble = dynamic(light: 0xE7E6FC, dark: 0x2C2B57)
    /// Hairlines: chips, the task row, the composer box (--border).
    static let border = dynamic(light: 0xE4E4E9, dark: 0x2F2F35)
    /// The faint grey of times and counts (--faint).
    static let faint = dynamic(light: 0xA0A0AA, dark: 0x66666F)
    /// The muted grey of group headers (--muted).
    static let muted = dynamic(light: 0x6B6B76, dark: 0x9C9CA7)
    /// An ask's soft amber box (--amber-soft) and its text colour (--amber).
    static let amberSoft = dynamic(light: 0xFEF6E0, dark: 0x2E2310)
    static let amberText = dynamic(light: 0xB45309, dark: 0xFBBF24)

    private static func dynamic(light: UInt32, dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let hex = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(
                red: CGFloat((hex >> 16) & 0xFF) / 255,
                green: CGFloat((hex >> 8) & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255,
                alpha: 1)
        })
    }

    static func color(_ status: TaskStatus) -> Color {
        switch status {
        case .working: working
        case .needsYou: needsYou
        case .stopped: stopped
        case .done: done
        }
    }

    /// A task's colour from the shared words: grey once closed or stopped by the person.
    static func color(_ tone: TaskTone) -> Color {
        switch tone {
        case .muted: .secondary
        case .needsYou: needsYou
        case .working: working
        case .failed: stopped
        case .done: done
        }
    }
}

/// A task's state as a small dot.
struct StatusDot: View {
    let status: TaskStatus

    var body: some View {
        Circle()
            .fill(Palette.color(status))
            .frame(width: 9, height: 9)
            .accessibilityHidden(true)
    }
}

/// The amber needs-you count.
struct Badge: View {
    let count: Int

    var body: some View {
        Text("\(count)")
            .font(.caption.weight(.bold).monospacedDigit())
            .foregroundStyle(Palette.amberText)
            .padding(.horizontal, 7)
            .frame(minWidth: 22, minHeight: 22)
            .background(Capsule().fill(Palette.amberSoft))
            .accessibilityLabel("\(count) need you")
    }
}
