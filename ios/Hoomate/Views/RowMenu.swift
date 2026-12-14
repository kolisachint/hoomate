import HoomateCore
import SwiftUI

/// A row's menu as the shared reorganise rules give it, the same lines as the Mac's: groups,
/// channels and tasks. Lines that act at once run here; Rename, Change emoji, New channel here,
/// Channel settings and Copy session line go to `open`, because the app shows something first.
struct RowMenuItems: View {
    @Environment(Store.self) private var store
    let key: String
    let open: (MenuEntry) -> Void

    var body: some View {
        ForEach(Array(store.rowMenu(key).enumerated()), id: \.offset) { _, entry in
            if entry.lineAbove { Divider() }
            Button(role: entry.danger ? .destructive : nil) {
                act(entry)
            } label: {
                if let why = entry.why, !entry.enabled {
                    Text(entry.label)
                    Text(why)
                } else {
                    Text(entry.label)
                }
            }
            .disabled(!entry.enabled)
        }
    }

    private func act(_ entry: MenuEntry) {
        switch entry.action {
        case .rename, .changeEmoji, .newChannel, .settings, .copySession:
            open(entry)
        case .archive:
            if store.run(entry, on: key) {
                store.notice = "Archived. Restore it in Settings › Channels."
            }
        default:
            store.run(entry, on: key)
        }
    }
}

/// The id after the kind in a row key: "channel:c1" gives "c1".
func rowId(_ key: String) -> String {
    guard let i = key.firstIndex(of: ":") else { return key }
    return String(key[key.index(after: i)...])
}

/// Change emoji: the picker grid; a tap sets it, Default goes back to the app's own.
struct EmojiSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let key: String
    let current: String

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 6), spacing: 10) {
                    ForEach(emojiGrid(), id: \.self) { e in
                        Button {
                            if store.setEmoji(row: key, to: e) { dismiss() }
                        } label: {
                            Text(e)
                                .font(.title)
                                .frame(width: 48, height: 48)
                                .background(
                                    RoundedRectangle(cornerRadius: 10)
                                        .fill(e == current ? Palette.accent.opacity(0.2) : .clear)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("emoji:\(e)")
                    }
                }
                .padding()
            }
            .navigationTitle("Emoji")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Default") {
                        if store.setEmoji(row: key, to: "") { dismiss() }
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

/// A row key and the emoji it shows now, for the emoji sheet.
struct EmojiTarget: Identifiable {
    let key: String
    let current: String
    var id: String { key }
}
