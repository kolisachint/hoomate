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
    @State private var renaming: Renaming?
    @State private var adding: Adding?
    @State private var name = ""

    enum Renaming: Equatable {
        case group(String)
        case channel(String)
    }

    enum Adding: Equatable {
        case group
        case channel(groupId: String)
    }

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
                            HStack {
                                WorkspaceRow(
                                    emoji: channel.emoji, title: channel.name, line: channel.line,
                                    badge: Int(channel.needsYou)
                                ) {
                                    path.append(.channel(channel.id))
                                }
                                .accessibilityIdentifier("row.channel:\(channel.id)")
                                if editing {
                                    Menu { channelMenu(channel.id) } label: {
                                        Image(systemName: "ellipsis.circle").font(.title3)
                                    }
                                    .accessibilityLabel("Channel actions")
                                    .accessibilityIdentifier("edit.channel:\(channel.id)")
                                }
                            }
                            .contextMenu { channelMenu(channel.id) }
                            .swipeActions(edge: .trailing) {
                                Button("Archive", role: .destructive) { archive(channel.id) }
                                Button("Rename") { rename(.channel(channel.id), channel.name) }
                                    .tint(Palette.accent)
                            }
                        }
                        if group.channels.isEmpty {
                            Text("No channels").foregroundStyle(.secondary)
                        }
                        if editing {
                            Button("＋ New channel") { name = ""; adding = .channel(groupId: group.id) }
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
                            Menu { groupMenu(group.id, empty: group.channels.isEmpty) } label: {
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
                    Button("＋ New group") { name = ""; adding = .group }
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
        .alert(adding == .group ? "New group" : "New channel",
               isPresented: Binding(get: { adding != nil }, set: { if !$0 { adding = nil } })) {
            TextField("Name", text: $name)
            Button("Add") {
                switch adding {
                case .group: store.addGroup(name: name, emoji: "")
                case .channel(let g): store.addChannel(group: g, name: name)
                case nil: break
                }
                adding = nil
            }
            Button("Cancel", role: .cancel) { adding = nil }
        } message: {
            if case .channel = adding { Text("It gets its own folder on your laptop.") }
        }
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

    /// Rename, emoji, move to another group, settings and archive for a channel.
    @ViewBuilder private func channelMenu(_ id: String) -> some View {
        if let edit = store.channelEdit(id) {
            Button("Rename") { rename(.channel(id), edit.name) }
            Menu("Emoji") {
                ForEach(emojiChoices(), id: \.self) { e in
                    Button(e) {
                        var c = edit
                        c.emoji = e
                        store.save(c)
                    }
                }
            }
            Menu("Move to") {
                ForEach(store.groupEdits.filter { !$0.archived && $0.id != edit.groupId }, id: \.id) { g in
                    Button("\(g.emoji.isEmpty ? "🗂️" : g.emoji) \(g.name)") {
                        var c = edit
                        c.groupId = g.id
                        store.save(c)
                    }
                }
            }
            Button("Channel settings") { path.append(.channelSettings(id)) }
            Button("Archive", role: .destructive) { archive(id) }
        }
    }

    /// Rename, emoji, and archive (only when it has no channels) for a group.
    @ViewBuilder private func groupMenu(_ id: String, empty: Bool) -> some View {
        if let edit = store.groupEdits.first(where: { $0.id == id }) {
            Button("Rename") { rename(.group(id), edit.name) }
            Menu("Emoji") {
                ForEach(emojiChoices(), id: \.self) { e in
                    Button(e) {
                        var g = edit
                        g.emoji = e
                        store.save(g)
                    }
                }
            }
            if empty {
                Button("Archive group", role: .destructive) {
                    var g = edit
                    g.archived = true
                    store.save(g)
                }
            }
        }
    }

    private func rename(_ what: Renaming, _ current: String) {
        name = current
        renaming = what
    }

    private func finishRename() {
        switch renaming {
        case .group(let id):
            if var g = store.groupEdits.first(where: { $0.id == id }) {
                g.name = name
                store.save(g)
            }
        case .channel(let id):
            if var c = store.channelEdit(id) {
                c.name = name
                store.save(c)
            }
        case nil: break
        }
        renaming = nil
    }

    /// Archives a channel. The laptop refuses while one of its tasks runs, and says so.
    private func archive(_ id: String) {
        guard var c = store.channelEdit(id) else { return }
        c.archived = true
        if store.save(c) { store.notice = "Archived. Restore it in Settings › Channels." }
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
