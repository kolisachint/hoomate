import HoomateCore
import SwiftUI

/// The desktop theme's colours: one accent (indigo) and one needs-you colour (amber).
enum Palette {
    static let accent = Color("AccentColor")
    static let needsYou = Color(red: 0.85, green: 0.47, blue: 0.02)
    static let working = Color(red: 0.31, green: 0.27, blue: 0.90)
    static let stopped = Color(red: 0.86, green: 0.15, blue: 0.15)
    static let done = Color(red: 0.09, green: 0.64, blue: 0.29)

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
            .font(.caption.weight(.semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(Capsule().fill(Palette.needsYou))
            .accessibilityLabel("\(count) need you")
    }
}
