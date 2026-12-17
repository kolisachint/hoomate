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
    @ScaledMetric(relativeTo: .callout) private var searchHeight: CGFloat = 36

    /// "4 files · what you sent and what the agents made", under 📎 Files (counted in the core).
    private var filesLine: String { store.filesLine }

    var body: some View {
        let needs = store.needsYouFeed
        List {
            Section {
                // The prototype's grey search pill, on the page rather than in a card.
                Button { store.searching = true } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                        Text("Search")
                        Spacer(minLength: 0)
                    }
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .frame(minHeight: searchHeight)
                    .background(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Color(uiColor: .tertiarySystemFill)))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .accessibilityIdentifier("nav.search")
            } header: {
                ConnectionLine()
            }
            if !needs.isEmpty && !editing {
                Section {
                    ForEach(needs, id: \.message.id) { entry in
                        NeedsYouRow(entry: entry) { open(entry) }
                            .listRowBackground(Palette.panel)
                    }
                } header: {
                    Text("🙋 Needs you · \(needs.count)")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Palette.amberText)
                        .textCase(nil)
                }
            }
            // 📎 Files and 🏠 Home share one card, as on the prototype's phone.
            if !editing, store.home != nil || store.filesRow != nil {
                Section {
                    if let files = store.filesRow {
                        WorkspaceRow(emoji: files.emoji, title: files.label, line: filesLine, badge: 0) {
                            path.append(.files)
                        }
                        .listRowBackground(Palette.panel)
                        .accessibilityIdentifier("row.files")
                    }
                    if let home = store.home {
                        WorkspaceRow(emoji: "🏠", title: "Home", line: store.homeLine, badge: 0) {
                            path.append(.channel(home.id))
                        }
                        .listRowBackground(Palette.panel)
                        .accessibilityIdentifier("row.home")
                    }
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
                                    badge: Int(channel.needsYou), editing: editing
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
                            .listRowBackground(Palette.panel)
                            .rowDrag("channel:\(channel.id)", on: editing && store.canDrag("channel:\(channel.id)"))
                            .dropDestination(for: String.self) { items, _ in
                                reorder(items, onto: "channel:\(channel.id)")
                            }
                            .contextMenu { menu("channel:\(channel.id)", channel.name, channel.emoji) }
                            .swipeActions(edge: .trailing) {
                                Button("Archive", role: .destructive) { archive(channel.id) }
                                Button("Rename") { rename("channel:\(channel.id)", channel.name) }
                                    .tint(Palette.accent)
                            }
                        }
                        if group.channels.isEmpty {
                            Text("No channels")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .listRowBackground(Palette.panel)
                        }
                        if editing {
                            Button("＋ New channel") { adding = .channel(groupId: group.id) }
                                .fontWeight(.semibold)
                                .listRowBackground(Palette.panel)
                                .accessibilityIdentifier("edit.newchannel:\(group.id)")
                        }
                    }
                } header: {
                    HStack {
                        // Edit mode: the grip leads the header, the ⋯ menu sits on the right.
                        if editing {
                            Image(systemName: "line.3.horizontal")
                                .font(.body)
                                .foregroundStyle(Palette.faint)
                        }
                        Button { toggle(group.id) } label: {
                            HStack(spacing: 6) {
                                if !editing {
                                    Image(systemName: "chevron.down")
                                        .font(.caption2.weight(.semibold))
                                        .rotationEffect(.degrees(shut ? -90 : 0))
                                }
                                Text("\(group.emoji) \(group.name)")
                                    .font(.footnote.weight(.semibold))
                                    .textCase(nil)
                            }
                            .foregroundStyle(Palette.muted)
                        }
                        .buttonStyle(.plain)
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
                    .rowDrag("group:\(group.id)", on: editing && store.canDrag("group:\(group.id)"))
                    .dropDestination(for: String.self) { items, _ in
                        reorder(items, onto: "group:\(group.id)")
                    }
                }
            }
            if editing {
                Section {
                    Button("＋ New group") { adding = .group }
                        .fontWeight(.semibold)
                        .listRowBackground(Palette.panel)
                        .accessibilityIdentifier("edit.newgroup")
                } footer: {
                    Text("Archived channels are in Settings › Channels.")
                }
            }
        }
        .listStyle(.insetGrouped)
        // The prototype's look: the page white (near black in dark), the cards a shade of grey,
        // groups 16 pt apart.
        .scrollContentBackground(.hidden)
        .background(Palette.bg)
        .listSectionSpacing(.compact)
        .environment(\.defaultMinListRowHeight, 48)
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
                Button { path.append(.settings) } label: { Image(systemName: "gearshape") }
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

    /// Drops the dragged row on this one. The laptop's rules decide where it lands; the phone only
    /// passes the two row keys on.
    private func reorder(_ items: [String], onto key: String) -> Bool {
        guard let dragged = items.first, store.canDrop(dragged, onto: key) else { return false }
        return store.drop(dragged, onto: key)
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
            if store.hostName.isEmpty {
                Text(word)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                // The name gives way first (middle cut); the status keeps its words, and the
                // offline sentence wraps onto a second line.
                Text(store.hostName)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Text("· \(word)")
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                    .layoutPriority(1)
            }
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
    /// Edit mode: a grip in place of the chevron; the row is dragged by it.
    var editing = false
    let open: () -> Void
    @ScaledMetric(relativeTo: .title3) private var emojiWidth: CGFloat = 26

    var body: some View {
        Button(action: open) {
            HStack(spacing: 11) {
                // Edit mode: the grip leads, then the name alone; the ⋯ menu sits on the right.
                if editing {
                    Image(systemName: "line.3.horizontal")
                        .font(.body)
                        .foregroundStyle(Palette.faint)
                }
                Text(emoji).font(.title3).frame(minWidth: emojiWidth)
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.callout).foregroundStyle(.primary).lineLimit(1)
                    if !line.isEmpty && !editing {
                        Text(line)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if badge > 0 && !editing { Badge(count: badge) }
                if !editing {
                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Palette.faint)
                }
            }
            .frame(minHeight: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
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

private extension View {
    /// Lets a row be dragged by its key, only in Edit mode and where the laptop's rules allow it.
    @ViewBuilder func rowDrag(_ key: String, on: Bool) -> some View {
        if on {
            draggable(key)
        } else {
            self
        }
    }
}
