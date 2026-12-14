import HoomateCore
import SwiftUI

/// The first screen, as the v2 prototype draws it: the host and its connection, Search, what
/// needs you, 🏠 Home, then each group (folds with a tap) and its channels with their count lines.
struct WorkspaceScreen: View {
    @Environment(Store.self) private var store
    @Binding var path: [Route]
    /// The groups folded on this phone.
    @AppStorage("foldedGroups") private var foldedRaw = ""

    var body: some View {
        let needs = store.needsYouFeed
        List {
            Section {
                Button { store.searching = true } label: {
                    Label("Search", systemImage: "magnifyingglass")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .accessibilityIdentifier("nav.search")
            } header: {
                ConnectionLine()
            }
            if !needs.isEmpty {
                Section {
                    ForEach(needs, id: \.message.id) { entry in
                        NeedsYouRow(entry: entry) { open(entry) }
                    }
                } header: {
                    Text("🙋 Needs you · \(needs.count)")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Palette.needsYou)
                        .textCase(nil)
                }
            }
            if let home = store.home {
                Section {
                    WorkspaceRow(emoji: "🏠", title: "Home", line: store.homeLine, badge: 0) {
                        path.append(.channel(home.id))
                    }
                    .accessibilityIdentifier("row.home")
                }
            }
            ForEach(store.groups, id: \.id) { group in
                let shut = folded.contains(group.id)
                Section {
                    if !shut {
                        ForEach(group.channels, id: \.id) { channel in
                            WorkspaceRow(
                                emoji: channel.emoji, title: channel.name, line: channel.line,
                                badge: Int(channel.needsYou)
                            ) {
                                path.append(.channel(channel.id))
                            }
                            .accessibilityIdentifier("row.channel:\(channel.id)")
                        }
                        if group.channels.isEmpty {
                            Text("No channels").foregroundStyle(.secondary)
                        }
                    }
                } header: {
                    Button { toggle(group.id) } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "chevron.down")
                                .font(.caption.weight(.semibold))
                                .rotationEffect(.degrees(shut ? -90 : 0))
                            Text("\(group.emoji) \(group.name)")
                                .font(.subheadline.weight(.semibold))
                                .textCase(nil)
                        }
                        .foregroundStyle(.secondary)
                    }
                    .accessibilityIdentifier("group.\(group.id)")
                    .accessibilityLabel(shut ? "\(group.name), folded" : group.name)
                }
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("hoomate")
        .navigationBarTitleDisplayMode(.large)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { path.append(.settings) } label: { Text("⚙️") }
                    .accessibilityLabel("Settings")
                    .accessibilityIdentifier("nav.settings")
            }
        }
    }

    private var folded: Set<String> {
        Set(foldedRaw.split(separator: ",").map(String.init))
    }

    private func toggle(_ group: String) {
        var set = folded
        if set.contains(group) { set.remove(group) } else { set.insert(group) }
        foldedRaw = set.sorted().joined(separator: ",")
    }

    /// A task's ask opens the task (under its channel, so Back lands there); the channel
    /// agent's own question opens the channel.
    private func open(_ entry: FeedEntry) {
        if let task = entry.message.taskId {
            path.append(contentsOf: [.channel(entry.channelId), .task(task)])
        } else {
            path.append(.channel(entry.channelId))
        }
    }
}

/// "MacBook · connected" with a dot, under the large title.
private struct ConnectionLine: View {
    @Environment(Store.self) private var store

    var body: some View {
        let (word, color): (String, Color) =
            switch store.conn {
            case .connected: ("connected", Palette.done)
            case .connecting: ("connecting", .secondary)
            case .offline: ("offline", Palette.needsYou)
            case .refused: ("refused", Palette.stopped)
            }
        HStack(spacing: 6) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(store.hostName.isEmpty ? word : "\(store.hostName) · \(word)")
        }
        .font(.footnote)
        .textCase(nil)
        .accessibilityIdentifier("connection.line")
    }
}

/// A channel (or Home) row: its emoji, its name, the line under it and the amber count.
struct WorkspaceRow: View {
    let emoji: String
    let title: String
    let line: String
    let badge: Int
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                Text(emoji).font(.title3)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).foregroundStyle(.primary).lineLimit(1)
                    if !line.isEmpty {
                        Text(line)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer()
                if badge > 0 { Badge(count: badge) }
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.tertiary)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
    }
}

/// One ask in 🙋 Needs you: the channel's emoji, the task (or "<channel> agent") and the question.
private struct NeedsYouRow: View {
    @Environment(Store.self) private var store
    let entry: FeedEntry
    let open: () -> Void

    var body: some View {
        let title =
            entry.message.taskId.flatMap { store.task($0)?.title } ?? "\(entry.channelName) agent"
        let question = entry.message.item?.ask?.question ?? entry.message.text
        WorkspaceRow(emoji: entry.channelEmoji, title: title, line: question, badge: 0, open: open)
            .accessibilityIdentifier("needs.\(entry.message.taskId.map { "task:\($0)" } ?? "channel:\(entry.channelId)")")
    }
}
