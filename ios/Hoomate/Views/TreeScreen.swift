import HoomateCore
import SwiftUI

/// The tree, drilled down on the iPhone: Home, then each group and its channels, with the amber
/// needs-you counts. "Needs you" lists every task that waits on the person instead.
struct TreeScreen: View {
    @Environment(Store.self) private var store
    @Binding var path: [Route]

    var body: some View {
        @Bindable var store = store
        let needsYouOnly = store.needsYouOnly
        // The channels are folded here: their tasks are one tap away, on the channel screen.
        let folded = ["home"] + store.channels.map { "channel:\($0.id)" }
        let rows = store.tree(needsYou: needsYouOnly, folded: needsYouOnly ? [] : folded)
        List {
            Section {
                Picker("Show", selection: $store.needsYouOnly) {
                    Text("All").tag(false)
                    Text(store.needsYou > 0 ? "Needs you (\(store.needsYou))" : "Needs you").tag(true)
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
                .accessibilityIdentifier("tree.filter")
            }
            if needsYouOnly && rows.allSatisfy({ $0.rowType != .task }) {
                Text("Nothing needs you right now.")
                    .foregroundStyle(.secondary)
            }
            ForEach(rows, id: \.key) { row in
                TreeRowView(row: row, open: open)
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle(store.hostName.isEmpty ? "hoomate" : store.hostName)
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { SearchButton() }
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Button("Pair with another laptop", role: .destructive) { store.unpair() }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityLabel("More")
            }
        }
    }

    private func open(_ row: TreeRow) {
        switch row.rowType {
        case .task: path.append(.task(row.id))
        case .home, .channel, .done:
            if let channel = row.channelId { path.append(.channel(channel)) }
        case .group: break
        }
    }
}

private struct TreeRowView: View {
    let row: TreeRow
    let open: (TreeRow) -> Void

    var body: some View {
        switch row.rowType {
        case .group:
            Text(row.label.uppercased())
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .listRowBackground(Color.clear)
                .padding(.top, 8)
        default:
            Button { open(row) } label: {
                HStack(spacing: 10) {
                    icon
                    Text(row.label)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Spacer()
                    if row.badge > 0 { Badge(count: Int(row.badge)) }
                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
                .frame(minHeight: 44)
                .padding(.leading, row.rowType == .task ? 12 : 0)
                .contentShape(Rectangle())
            }
            .accessibilityIdentifier("row.\(row.key)")
        }
    }

    @ViewBuilder private var icon: some View {
        switch row.rowType {
        case .home: Image(systemName: "house").foregroundStyle(Palette.accent)
        case .channel: Image(systemName: "number").foregroundStyle(.secondary)
        case .task: StatusDot(status: row.state ?? .working)
        default: Image(systemName: "checkmark.circle").foregroundStyle(.secondary)
        }
    }
}
