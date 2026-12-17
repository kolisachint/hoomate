import HoomateCore
import SwiftUI

/// The search palette, as on the desktop (Cmd+K) and in Inkuno's search sheet: type to find a
/// channel or task, or `>` for commands. With nothing typed it lists what needs you, the open
/// tasks and the channels under their headings. The ranking is the shared Rust core's.
struct PaletteSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    let choose: (PaletteItem) -> Void

    var body: some View {
        let items = store.palette(query)
        NavigationStack {
            List {
                if items.isEmpty {
                    Text("Nothing matches. Type > for commands.")
                        .foregroundStyle(.secondary)
                } else if paletteBrowsing(query: query) {
                    ForEach(sections(items), id: \.0) { title, rows in
                        Section(title) { ForEach(rows, id: \.key) { row($0) } }
                    }
                } else {
                    ForEach(items, id: \.key) { row($0) }
                }
            }
            .listStyle(.insetGrouped)
            .searchable(
                text: $query, placement: .navigationBarDrawer(displayMode: .always),
                prompt: "Search, or > for commands"
            )
            .onSubmit(of: .search) { if let first = items.first { choose(first) } }
            .navigationTitle("Search")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("palette.sheet")
    }

    /// The rows grouped under their headings, in the order the core gave them.
    private func sections(_ items: [PaletteItem]) -> [(String, [PaletteItem])] {
        var out: [(String, [PaletteItem])] = []
        for item in items {
            if out.last?.0 == item.section {
                out[out.count - 1].1.append(item)
            } else {
                out.append((item.section, [item]))
            }
        }
        return out
    }

    private func row(_ item: PaletteItem) -> some View {
        Button { choose(item) } label: {
            HStack(spacing: 10) {
                icon(item)
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.title)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    if !item.detail.isEmpty {
                        Text(item.detail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer()
            }
            .contentShape(Rectangle())
        }
        // Plain, so the title keeps its primary colour (not the accent a List button takes).
        .buttonStyle(.plain)
        .accessibilityIdentifier("palette.\(item.id)")
    }

    @ViewBuilder
    private func icon(_ item: PaletteItem) -> some View {
        if !item.emoji.isEmpty {
            // Decoration: VoiceOver reads the row's title first, as before the emoji.
            Text(item.emoji).frame(width: 20).accessibilityHidden(true)
        } else {
            fallbackIcon(item)
        }
    }

    @ViewBuilder
    private func fallbackIcon(_ item: PaletteItem) -> some View {
        switch item.kind {
        case .channel:
            Image(systemName: "number").foregroundStyle(.secondary).frame(width: 20)
        case .task:
            Circle()
                .fill(Palette.color(item.state ?? .working))
                .frame(width: 10, height: 10)
                .frame(width: 20)
        case .command:
            Image(systemName: "chevron.right.2").foregroundStyle(.secondary).frame(width: 20)
        }
    }
}

extension PaletteItem {
    /// Unique across kinds: a channel and a task could share an id.
    var key: String { "\(kind)-\(id)" }
}
