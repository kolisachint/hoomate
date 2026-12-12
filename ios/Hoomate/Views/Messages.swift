import HoomateCore
import SwiftUI

/// One message in a feed or a thread: the person's on the right in the accent, the others on the
/// left, and the host's activity lines small and grey.
struct MessageBubble: View {
    let message: MessageInfo

    var body: some View {
        switch message.writer {
        case .activity:
            Text(message.text)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 4)
        case .you:
            HStack {
                Spacer(minLength: 48)
                Text(message.text)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(RoundedRectangle(cornerRadius: 18).fill(Palette.accent))
            }
        case .coordinator, .worker:
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text(message.writer == .worker ? "Worker" : "Claude")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    Text(message.text)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .background(
                            RoundedRectangle(cornerRadius: 18).fill(Color(.secondarySystemBackground)))
                }
                Spacer(minLength: 48)
            }
        }
    }
}

/// The bottom box: one line of text and Send. The text stays when sending fails.
struct Composer: View {
    let placeholder: String
    let send: (String) -> Bool
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField(placeholder, text: $text, axis: .vertical)
                .lineLimit(1...5)
                .focused($focused)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(RoundedRectangle(cornerRadius: 20).fill(Color(.secondarySystemBackground)))
                .accessibilityIdentifier("composer.field")
            Button {
                let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
                if !line.isEmpty, send(line) { text = "" }
            } label: {
                Image(systemName: "arrow.up.circle.fill")
                    .font(.system(size: 32))
            }
            .frame(minWidth: 44, minHeight: 44)
            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("composer.send")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
    }
}
