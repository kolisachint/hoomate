import HoomateCore
import SwiftUI

// The places: Home, Chat, Channels, Artefacts, and Scheduled over Home.

// MARK: Home

/// What waits on the person first, then what is new, what works, and what runs next.
struct HomeView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    /// The card that is open; the first one without a pick.
    @State private var card: String?
    @State private var allTurns = false
    @State private var showDecided = false

    /// From this many on, Home shows some and says how many more there are.
    private static let many = 7
    private static let some = 5

    var body: some View {
        PageScroll {
            if let home = store.home {
                PageHead(title: home.greeting, line: home.line) {
                    HeadButton(icon: "gearshape", label: "Settings", id: "home.settings") {
                        nav.open(.settings)
                    }
                }
                OfflineLine()
                if let morning = home.morning { QuietLine(morning) }
                turns(home.turns)
                fresh(home.fresh)
                working(home)
                scheduled(home.next)
                decided(home)
            }
        }
        .framed(nil)
    }

    @ViewBuilder private func turns(_ turns: [Turn]) -> some View {
        if !turns.isEmpty {
            let open = turns.first { $0.key == card }?.key ?? turns.first?.key
            let all = allTurns || turns.count < Self.many
            let shown = turns.enumerated().filter { all || $0.offset < Self.some || $0.element.key == open }
            PartHead(title: "Your turn")
            ForEach(shown.map(\.element), id: \.key) { turn in
                if turn.key == open { openCard(turn) } else { shutCard(turn) }
            }
            if shown.count < turns.count {
                WordButton("Show \(turns.count - shown.count) more", id: "home.moreturns") { allTurns = true }
            }
        }
    }

    private func openCard(_ turn: Turn) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                nav.open(turn.taskId.map { Page.task($0) } ?? Page.channel(turn.channelId))
            } label: {
                HStack(spacing: 7) {
                    Text(turn.channelEmoji)
                    Text(turn.title).lineLimit(1)
                    Spacer(minLength: 6)
                    Text(turn.age).foregroundStyle(Palette.faint)
                    Chevron()
                }
                .font(.footnote)
                .foregroundStyle(Palette.muted)
                .frame(minHeight: 28)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("turn.open")
            TurnBlock(turn: turn)
        }
        .padding(14)
        .cardBack(edge: Palette.amberLine.opacity(0.55))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("turn.card")
    }

    private func shutCard(_ turn: Turn) -> some View {
        Button { withAnimation(.easeOut(duration: 0.18)) { card = turn.key } } label: {
            HStack(spacing: 9) {
                MarkView(mark: turn.stopped ? .stopped : .needsYou)
                VStack(alignment: .leading, spacing: 2) {
                    Text(turn.question).font(.callout.weight(.medium)).foregroundStyle(Palette.text).lineLimit(1)
                    Text(turn.title).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                }
                Spacer(minLength: 4)
                Text(turn.channelEmoji)
            }
            .rowRoom()
            .cardBack()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("turn.shut")
    }

    @ViewBuilder private func fresh(_ fresh: [Fresh]) -> some View {
        if !fresh.isEmpty {
            PartHead(title: "New for you") {
                WordButton("Mark all as seen", id: "home.seen") { store.run { try $0.seenAll() } }
            }
            CardList(items: fresh) { item in
                if let artefact = item.artefact {
                    ArtefactLine(row: artefact)
                } else {
                    result(item)
                }
            }
        }
    }

    /// A result that made no artefact: its words.
    private func result(_ item: Fresh) -> some View {
        Button { nav.open(.task(item.taskId)) } label: {
            HStack(spacing: 12) {
                KindTag(tag: "DONE", kind: .other)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(item.text).font(.callout.weight(.medium)).foregroundStyle(Palette.text).lineLimit(1)
                        NewDot()
                    }
                    Text(item.detail).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                }
                Spacer(minLength: 4)
                Chevron()
            }
            .rowRoom()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("result.\(item.taskId)")
    }

    @ViewBuilder private func working(_ home: HomePage) -> some View {
        if !home.working.isEmpty {
            PartHead(title: "Working now")
            CardList(items: home.working) { WorkLine(row: $0) }
            if home.moreWorking > 0 { QuietLine("\(home.moreWorking) more") }
        }
    }

    @ViewBuilder private func scheduled(_ next: [ScheduleRow]) -> some View {
        PartHead(title: "Scheduled") {
            WordButton("See all", id: "home.scheduled") { nav.open(.scheduled) }
        }
        if next.isEmpty {
            QuietLine("Nothing is scheduled.").rowRoom().cardBack()
        } else {
            CardList(items: next) { NextLine(row: $0) }
        }
    }

    @ViewBuilder private func decided(_ home: HomePage) -> some View {
        if home.decidedCount > 0 {
            PartHead(title: "Decided", count: Int(home.decidedCount)) {
                WordButton(showDecided ? "Hide" : "Show", id: "home.decided") { showDecided.toggle() }
            }
            if showDecided {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(home.decided.enumerated()), id: \.offset) { _, item in
                        DecisionLine(decision: item, withTask: true)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .cardBack()
            }
        }
    }
}

// MARK: Chat

/// The person's chats, newest first, and a box to start one.
struct ChatView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    @State private var all = false
    @State private var showOld = false

    var body: some View {
        let chats = store.read([]) { $0.chats(archived: false) }
        let old = store.read([]) { $0.chats(archived: true) }
        PageScroll {
            PageHead(title: PlaceId.chat.name) {
                HeadButton(icon: "magnifyingglass", label: "Find", id: "chat.find") { nav.show(.ask) }
            }
            OfflineLine()
            if chats.isEmpty {
                QuietLine("No chats yet").padding(.top, 8)
            } else {
                let some = all || chats.count < 8 ? chats : Array(chats.prefix(7))
                CardList(items: some) { line($0) }.padding(.top, 8)
                if some.count < chats.count {
                    WordButton("Show all \(chats.count)", id: "chat.all") { all = true }
                }
            }
            if !old.isEmpty {
                PartHead(title: "Archived", count: old.count) {
                    WordButton(showOld ? "Hide" : "Show", id: "chat.archived") { showOld.toggle() }
                }
                if showOld {
                    CardList(items: old) { oldLine($0) }
                    if let note = store.read(nil, { $0.chatsNote() }) { QuietLine(note) }
                }
            }
        }
        .framed(nil) { MessageBox(to: .newChat, hint: "Ask anything") }
    }

    private func line(_ chat: ChatRow) -> some View {
        Button { nav.open(.channel(chat.id)) } label: {
            HStack(spacing: 10) {
                names(chat.name, chat.detail)
                Spacer(minLength: 4)
                Text(chat.age).font(.footnote).foregroundStyle(Palette.faint)
            }
            .rowRoom()
        }
        .buttonStyle(.plain)
        .nodeMenu(.channel(chat.id))
        .accessibilityIdentifier("row.chat.\(chat.name)")
    }

    private func oldLine(_ chat: ChatRow) -> some View {
        HStack(spacing: 10) {
            names(chat.name, chat.age == "now" ? "Last used just now" : "Last used \(chat.age) ago")
            Spacer(minLength: 4)
            Button("Restore") {
                if var edit = store.channelEdit(chat.id) {
                    edit.archived = false
                    store.save(edit)
                }
            }
            .buttonStyle(WideButton(wide: false))
        }
        .rowRoom()
    }

    private func names(_ name: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).font(.callout.weight(.medium)).foregroundStyle(Palette.text).lineLimit(1)
            if !detail.isEmpty {
                Text(detail).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
            }
        }
    }
}

// MARK: Channels

/// The groups with their channels. Edit arranges them: drag a row, or use its menu.
struct ChannelsView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    /// Groups the person folded, kept on this phone.
    @AppStorage("shutGroups") private var shut = ""

    var body: some View {
        Group {
            if nav.arranging { arranging } else { list }
        }
        .framed(nil)
    }

    private var head: some View {
        PageHead(title: PlaceId.channels.name) {
            Button(nav.arranging ? "Done" : "Edit") { nav.arranging.toggle() }
                .font(.callout.weight(.medium))
                .foregroundStyle(Palette.accent)
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("channels.edit")
        }
    }

    /// The laptop the channels are on.
    private var laptop: some View {
        HStack(spacing: 6) {
            Circle().fill(store.offline ? Palette.faint : Palette.green).frame(width: 7, height: 7)
            Text(store.hostName + (store.offline ? ", offline" : ""))
        }
        .font(.subheadline)
        .foregroundStyle(Palette.muted)
    }

    // Reading: a list, so that a row can be swiped.

    private var list: some View {
        ScrollViewReader { reader in
            List {
                VStack(alignment: .leading, spacing: 4) {
                    head
                    laptop
                    OfflineLine()
                }
                .plainRow()
                .id("page")
                ForEach(store.groups, id: \.id) { group in
                    Section {
                        if !isShut(group) {
                            ForEach(group.channels, id: \.id) { row($0) }
                            if group.channels.isEmpty {
                                QuietLine("No channels yet").listRowBackground(Palette.card)
                            }
                        }
                    } header: {
                        if !group.name.isEmpty { header(group) }
                    }
                }
                NewButtons().plainRow()
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .contentMargins(.top, 0, for: .scrollContent)
            .listSectionSpacing(14)
            .onChange(of: nav.toTop) { _, _ in
                withAnimation { reader.scrollTo("page", anchor: .top) }
            }
        }
    }

    private func header(_ group: GroupRow) -> some View {
        Button { fold(group) } label: {
            HStack(spacing: 7) {
                Image(systemName: isShut(group) ? "chevron.right" : "chevron.down")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Palette.faint)
                Text("\(group.emoji) \(group.name)")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Palette.muted)
                if isShut(group), group.waits > 0 { AmberCount(count: Int(group.waits)) }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .textCase(nil)
        .contextMenu { NodeLines(node: .group(group.id)) }
        .accessibilityIdentifier("group.\(group.name)")
    }

    private func row(_ channel: ChannelRow) -> some View {
        Button { nav.open(.channel(channel.id)) } label: {
            HStack(spacing: 11) {
                Text(channel.emoji).font(.title3)
                VStack(alignment: .leading, spacing: 2) {
                    Text(channel.name)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                    if !channel.detail.isEmpty {
                        Text(channel.detail).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if channel.waits > 0 { AmberCount(count: Int(channel.waits)) }
                Chevron()
            }
            .frame(minHeight: 40)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .listRowBackground(Palette.card)
        .listRowSeparatorTint(Palette.border)
        .nodeMenu(.channel(channel.id))
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            let lines = store.menu(.channel(channel.id))
            if lines.contains(where: { $0.action == .archive && $0.enabled }) {
                Button("Archive") {
                    store.tell { try $0.act(node: .channel(channel.id), action: .archive) }
                }
                .tint(Palette.amberLine)
            }
            if lines.contains(where: { $0.action == .rename && $0.enabled }) {
                Button("Rename") { nav.show(.name(.channel(channel.id))) }.tint(Palette.accent)
            }
        }
        .accessibilityIdentifier("row.channel.\(channel.name)")
    }

    private func isShut(_ group: GroupRow) -> Bool {
        shut.split(separator: "\n").contains(Substring(group.id))
    }

    private func fold(_ group: GroupRow) {
        var ids = shut.split(separator: "\n").map(String.init)
        if let at = ids.firstIndex(of: group.id) { ids.remove(at: at) } else { ids.append(group.id) }
        withAnimation(.easeOut(duration: 0.18)) { shut = ids.joined(separator: "\n") }
    }

    // Arranging: every row can be dragged onto another, and has its menu.

    private var arranging: some View {
        PageScroll {
            head
            laptop
            ForEach(store.groups, id: \.id) { group in
                VStack(alignment: .leading, spacing: 6) {
                    if !group.name.isEmpty {
                        ArrangeRow(node: .group(group.id), emoji: group.emoji, name: group.name, big: true)
                            .padding(.top, 14)
                    }
                    VStack(spacing: 0) {
                        ForEach(group.channels, id: \.id) { channel in
                            if channel.id != group.channels.first?.id { Hairline() }
                            ArrangeRow(node: .channel(channel.id), emoji: channel.emoji, name: channel.name)
                        }
                        if group.channels.isEmpty { QuietLine("No channels yet").rowRoom() }
                    }
                    .cardBack()
                }
            }
            NewButtons().padding(.top, 14)
        }
    }
}

extension View {
    /// A row of a List that looks like no row.
    fileprivate func plainRow() -> some View {
        listRowInsets(EdgeInsets())
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
    }
}

/// A group or a channel while arranging.
private struct ArrangeRow: View {
    @Environment(Store.self) private var store
    let node: MenuNode
    let emoji: String
    let name: String
    var big = false
    @State private var over = false

    var body: some View {
        let moves = store.read(false) { $0.canDrag(node: node) }
        HStack(spacing: 11) {
            if moves {
                Image(systemName: "line.3.horizontal").foregroundStyle(Palette.faint).accessibilityHidden(true)
            }
            Text(emoji)
            Text(name)
                .font(big ? .subheadline.weight(.semibold) : .callout.weight(.medium))
                .foregroundStyle(big ? Palette.muted : Palette.text)
                .lineLimit(1)
            Spacer(minLength: 4)
            MoreButton(node: node)
        }
        .padding(.leading, big ? 2 : 14)
        .frame(minHeight: 48)
        .contentShape(Rectangle())
        .background(over ? Palette.selection : .clear)
        .draggable(key)
        .dropDestination(for: String.self) { keys, _ in
            guard let dragged = keys.first.flatMap(Self.node),
                  store.read(false, { $0.canDrop(dragged: dragged, onto: node) })
            else { return false }
            return store.tell { try $0.dropOn(dragged: dragged, onto: node) }
        } isTargeted: { over = $0 }
        .accessibilityIdentifier("arrange.\(name)")
    }

    private var key: String {
        switch node {
        case .group(let id): "hoomate-group:\(id)"
        case .channel(let id): "hoomate-channel:\(id)"
        default: ""
        }
    }

    private static func node(_ key: String) -> MenuNode? {
        if key.hasPrefix("hoomate-group:") { return .group(String(key.dropFirst(14))) }
        if key.hasPrefix("hoomate-channel:") { return .channel(String(key.dropFirst(16))) }
        return nil
    }
}

private struct NewButtons: View {
    @Environment(Nav.self) private var nav

    var body: some View {
        HStack(spacing: 10) {
            Button("New channel") { nav.show(.newChannel(group: nil, chat: nil)) }
                .accessibilityIdentifier("new.channel")
            Button("New group") { nav.show(.newGroup) }
                .accessibilityIdentifier("new.group")
        }
        .buttonStyle(WideButton())
    }
}

// MARK: Artefacts

/// Everything that was made or added, by day or by channel; or one channel's.
struct ArtefactsView: View {
    @Environment(Store.self) private var store
    let channelId: String?
    @State private var kind: FileKind?
    @State private var byChannel = false
    @State private var showRemoved = false

    var body: some View {
        let kinds = store.read([]) { $0.artefactKinds(channelId: channelId) }
        let picked = kind.flatMap { kinds.contains($0) ? $0 : nil }
        let groups = store.read([]) {
            $0.artefactGroups(channelId: channelId, kind: picked, byChannel: byChannel)
        }
        let removed = store.read([]) { $0.removedArtefacts(channelId: channelId) }
        PageScroll {
            PageHead(title: PlaceId.artefacts.name, line: place) { AddFilesButton(channelId: channelId) }
            OfflineLine()
            if kinds.count > 1 || (channelId == nil && !groups.isEmpty) {
                filters(kinds, picked)
            }
            if groups.isEmpty {
                QuietLine(store.read("") { $0.emptyArtefacts(inChannel: channelId != nil) }).padding(.top, 8)
            }
            ForEach(groups, id: \.title) { group in
                PartHead(title: group.title)
                CardList(items: group.rows) { ArtefactLine(row: $0) }
            }
            if !removed.isEmpty {
                PartHead(title: "Removed", count: removed.count) {
                    WordButton(showRemoved ? "Hide" : "Show", id: "artefacts.removed") { showRemoved.toggle() }
                }
                if showRemoved {
                    CardList(items: removed) { gone($0) }
                }
            }
        }
        .framed(channelId.map { Page.files($0) })
    }

    private var place: String {
        guard let id = channelId, let channel = store.channel(id) else { return "" }
        return channel.emoji.isEmpty ? channel.name : "\(channel.emoji) \(channel.name)"
    }

    private func filters(_ kinds: [FileKind], _ picked: FileKind?) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 7) {
                if kinds.count > 1 {
                    chip("All", on: picked == nil) { kind = nil }
                    ForEach(kinds, id: \.self) { one in
                        chip(kindName(kind: one), on: picked == one) { kind = picked == one ? nil : one }
                    }
                }
                if channelId == nil {
                    chip("By channel", on: byChannel, icon: "square.grid.2x2") { byChannel.toggle() }
                }
            }
            .padding(.vertical, 4)
        }
    }

    private func chip(_ name: String, on: Bool, icon: String? = nil, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if let icon { Image(systemName: icon).font(.footnote) }
                Text(name)
            }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(on ? Palette.accent : Palette.muted)
            .padding(.horizontal, 13)
            .frame(minHeight: 36)
            .background(Capsule().fill(on ? Palette.selection : Palette.card))
            .overlay(Capsule().strokeBorder(on ? Color.clear : Palette.border))
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier("filter.\(name)")
    }

    private func gone(_ row: ArtefactRow) -> some View {
        HStack(spacing: 12) {
            KindTag(tag: row.tag, kind: row.kind).opacity(0.6)
            VStack(alignment: .leading, spacing: 2) {
                Text(row.name).font(.callout).foregroundStyle(Palette.muted).lineLimit(1)
                Text(row.detail).font(.footnote).foregroundStyle(Palette.faint).lineLimit(1)
            }
            Spacer(minLength: 4)
            Button("Put back") { store.tell { try $0.putBack(artefactId: row.id) } }
                .buttonStyle(WideButton(wide: false))
        }
        .rowRoom()
    }
}

// MARK: Scheduled

/// Everything that runs by itself, by when it runs.
struct ScheduledView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav

    var body: some View {
        let groups = store.read([]) { $0.scheduleGroups() }
        PageScroll {
            PageHead(title: PlaceId.scheduled.name) {
                Button {
                    let form = store.read(nil) {
                        Optional($0.scheduleForm(text: "", channelId: nil, rule: nil))
                    }
                    if let form { nav.show(.schedule(form, fromBox: nil)) }
                } label: {
                    Label("New", systemImage: "plus")
                        .font(.callout.weight(.medium))
                        .foregroundStyle(Palette.accent)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("scheduled.new")
            }
            OfflineLine()
            if groups.isEmpty { QuietLine("Nothing is scheduled.").padding(.top, 8) }
            ForEach(groups, id: \.title) { group in
                PartHead(title: group.title)
                CardList(items: group.rows) { row($0) }
            }
        }
        .framed(.scheduled)
    }

    private func row(_ item: ScheduleRow) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Button {
                    if let form = store.read(nil, { $0.scheduleEdit(scheduleId: item.id) }) {
                        nav.show(.schedule(form, fromBox: nil))
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.title)
                            .font(.callout.weight(.medium))
                            .foregroundStyle(Palette.text)
                            .multilineTextAlignment(.leading)
                            .lineLimit(2)
                        Text([item.time, item.detail].filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.footnote)
                            .foregroundStyle(Palette.muted)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(Rectangle())
                    .opacity(item.on ? 1 : 0.6)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("schedule.\(item.title)")
                Toggle("On", isOn: Binding(
                    get: { item.on },
                    set: { on in store.tell { try $0.turnSchedule(scheduleId: item.id, on: on) } }))
                    .labelsHidden()
                    .accessibilityLabel("On: \(item.title)")
            }
            if let last = item.lastArtefact {
                WordButton("Last result: \(last.name)", id: "schedule.last") { nav.open(.artefact(last.id)) }
            } else if let running = item.runningTask {
                WordButton("Running now", id: "schedule.running") { nav.open(.task(running)) }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }
}
