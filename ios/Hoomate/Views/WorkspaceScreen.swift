import HoomateCore
import SwiftUI

/// The first screen, as the v2 prototype draws it: the host and its connection, Search, what
/// needs you, 🏠 Home, then each group (folds with a tap) and its channels with their count lines.
struct WorkspaceScreen: View {
    @Environment(Store.self) private var store
    @Binding var path: [Route]
    /// The groups folded on this phone.
    @AppStorage("foldedGroups") private var foldedRaw = ""
    /// Edit: ⋯ menus on groups and channels, and the New buttons.
    @State private var editing = false
    /// The row key being renamed.
    @State private var renaming: String?
    @State private var emojiFor: EmojiTarget?
    @State private var adding: NewItem?
    @State private var name = ""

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
            if !needs.isEmpty && !editing {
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
            if let home = store.home, !editing {
                Section {
                    WorkspaceRow(emoji: "🏠", title: "Home", line: store.homeLine, badge: 0) {
                        path.append(.channel(home.id))
                    }
                    .accessibilityIdentifier("row.home")
                }
            }
            if let files = store.filesRow, !editing {
                Section {
                    WorkspaceRow(emoji: files.emoji, title: files.label, line: "", badge: 0) {
                        path.append(.files)
                    }
                    .accessibilityIdentifier("row.files")
                }
            }
            ForEach(store.groups, id: \.id) { group in
                let shut = folded.contains(group.id) && !editing
                Section {
                    if !shut {
                        ForEach(group.channels, id: \.id) { channel in
                            HStack {
                                WorkspaceRow(
                                    emoji: channel.emoji, title: channel.name, line: channel.line,
                                    badge: Int(channel.needsYou)
                                ) {
                                    path.append(.channel(channel.id))
                                }
                                .accessibilityIdentifier("row.channel:\(channel.id)")
                                if editing {
                                    Menu { menu("channel:\(channel.id)", channel.name, channel.emoji) } label: {
                                        Image(systemName: "ellipsis.circle").font(.title3)
                                    }
                                    .accessibilityLabel("Channel actions")
                                    .accessibilityIdentifier("edit.channel:\(channel.id)")
                                }
                            }
                            .contextMenu { menu("channel:\(channel.id)", channel.name, channel.emoji) }
                            .swipeActions(edge: .trailing) {
                                Button("Archive", role: .destructive) { archive(channel.id) }
                                Button("Rename") { rename("channel:\(channel.id)", channel.name) }
                                    .tint(Palette.accent)
                            }
                        }
                        if group.channels.isEmpty {
                            Text("No channels").foregroundStyle(.secondary)
                        }
                        if editing {
                            Button("＋ New channel") { adding = .channel(groupId: group.id) }
                                .accessibilityIdentifier("edit.newchannel:\(group.id)")
                        }
                    }
                } header: {
                    HStack {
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
                        Spacer()
                        if editing {
                            Menu { menu("group:\(group.id)", group.name, group.emoji) } label: {
                                Image(systemName: "ellipsis.circle")
                            }
                            .accessibilityLabel("Group actions")
                            .accessibilityIdentifier("edit.group:\(group.id)")
                        }
                    }
                }
            }
            if editing {
                Section {
                    Button("＋ New group") { adding = .group }
                        .accessibilityIdentifier("edit.newgroup")
                } footer: {
                    Text("Archived channels are in Settings › Channels.")
                }
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle("hoomate")
        .navigationBarTitleDisplayMode(.large)
        .alert("Rename", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $name)
            Button("Save", action: finishRename)
            Button("Cancel", role: .cancel) { renaming = nil }
        }
        .sheet(item: $adding) { NewItemSheet(item: $0) }
        .sheet(item: $emojiFor) { EmojiSheet(key: $0.key, current: $0.current) }
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button(editing ? "Done" : "Edit") { withAnimation { editing.toggle() } }
                    .accessibilityIdentifier("nav.edit")
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button { path.append(.settings) } label: { Text("⚙️") }
                    .accessibilityLabel("Settings")
                    .accessibilityIdentifier("nav.settings")
            }
        }
    }

    /// The row's menu from the shared rules; the lines the app opens itself land here.
    private func menu(_ key: String, _ name: String, _ emoji: String) -> some View {
        RowMenuItems(key: key) { entry in
            switch entry.action {
            case .rename: rename(key, name)
            case .changeEmoji: emojiFor = EmojiTarget(key: key, current: emoji)
            case .newChannel: adding = .channel(groupId: rowId(key))
            case .settings: path.append(.channelSettings(rowId(key)))
            default: break
            }
        }
    }

    private func rename(_ key: String, _ current: String) {
        name = current
        renaming = key
    }

    private func finishRename() {
        if let key = renaming { store.rename(row: key, to: name) }
        renaming = nil
    }

    /// Archives a channel. The laptop refuses while one of its tasks runs, and says so.
    private func archive(_ id: String) {
        let key = "channel:\(id)"
        guard let entry = store.rowMenu(key).first(where: { $0.action == .archive }) else { return }
        if store.run(entry, on: key) { store.notice = "Archived. Restore it in Settings › Channels." }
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

/// "MacBook · Connected" with a dot, under the large title; the words are the Mac's.
private struct ConnectionLine: View {
    @Environment(Store.self) private var store

    var body: some View {
        let word = connLine(state: store.conn)
        let color: Color =
            switch store.conn {
            case .connected: Palette.done
            case .connecting: .secondary
            case .offline: Palette.needsYou
            case .refused: Palette.stopped
            }
        HStack(spacing: 6) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(store.hostName.isEmpty ? word : "\(store.hostName) · \(word)").lineLimit(1)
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
            entry.message.taskId.flatMap { store.task($0)?.title } ?? entry.agentName
        let question = entry.message.item?.ask?.question ?? entry.message.text
        WorkspaceRow(emoji: entry.channelEmoji, title: title, line: question, badge: 0, open: open)
            .accessibilityIdentifier("needs.\(entry.message.taskId.map { "task:\($0)" } ?? "channel:\(entry.channelId)")")
    }
}
