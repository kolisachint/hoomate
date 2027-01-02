import HoomateCore
import SwiftUI

// What comes up over the pages: ask or find, Now, and the forms.

struct SheetView: View {
    @Environment(Store.self) private var store
    let sheet: Sheet

    var body: some View {
        Group {
            switch sheet {
            case .ask: AskSheet()
            case .now: NowSheet()
            case .schedule(let form, let box): ScheduleSheet(form: form, box: box)
            case .name(let node): NameSheet(node: node)
            case .emoji(let node): EmojiSheet(node: node)
            case .move(let node): MoveSheet(node: node)
            case .handOver(let chat, let message): HandOverSheet(chat: chat, message: message)
            case .newGroup: NewSheet(channel: false, group: nil, chat: nil)
            case .newChannel(let group, let chat): NewSheet(channel: true, group: group, chat: chat)
            }
        }
        .foregroundStyle(Palette.text)
        .overlay(alignment: .top) { NoticePills() }
        .presentationBackground(Palette.bg)
        .preferredColorScheme(store.scheme)
    }
}

// MARK: Ask or find

/// The one box: it finds what is there, asks a channel or a chat, and schedules.
struct AskSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    @State private var words = ""
    /// The channel chosen with Change channel.
    @State private var picked: String?
    @FocusState private var focused: Bool

    /// The channel or chat that is open under it.
    private var from: String? {
        for page in nav.path.reversed() {
            switch page {
            case .channel(let id), .files(let id), .context(let id): return id
            case .task(let id): return store.task(id)?.channelId
            case .artefact(let id): return store.artefact(id)?.channelId
            default: continue
            }
        }
        return nil
    }

    var body: some View {
        let rows = store.read([]) { $0.askRows(query: words, from: from, picked: picked) }
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                HStack(spacing: 9) {
                    Image(systemName: "magnifyingglass").foregroundStyle(Palette.muted)
                    TextField("Ask, find or schedule", text: $words)
                        .focused($focused)
                        .submitLabel(.go)
                        .onSubmit { if let first = rows.first { run(first) } }
                        .accessibilityIdentifier("ask.field")
                    if !words.isEmpty {
                        Button { words = "" } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(Palette.faint)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Clear")
                    }
                }
                .padding(.horizontal, 14)
                .frame(height: 46)
                .background(Capsule().fill(Palette.card))
                .overlay(Capsule().strokeBorder(Palette.border))
                Button("Cancel") { nav.sheet = nil }
                    .foregroundStyle(Palette.accent)
                    .accessibilityIdentifier("ask.cancel")
            }
            .padding(16)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                        if !row.head.isEmpty {
                            Text(row.head)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(Palette.muted)
                                .padding(.top, index == 0 ? 0 : 16)
                                .padding(.bottom, 4)
                        }
                        Button { run(row) } label: { AskLine(row: row) }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("ask.row.\(index)")
                        if case .send(let channel, let rule) = row.go { targets(channel, rule) }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 20)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .onAppear { focused = true }
        .presentationDetents([.large])
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ask.sheet")
    }

    /// Where the words can go instead: another channel, or no channel at all.
    private func targets(_ channel: String?, _ rule: Rule?) -> some View {
        Menu {
            if rule == nil { Button("💬 New chat") { picked = "" } }
            ForEach(store.read([]) { $0.workChannels() }, id: \.id) { place in
                Button { picked = place.id } label: {
                    if place.id == channel {
                        Label(place.label, systemImage: "checkmark")
                    } else {
                        Text(place.label)
                    }
                }
            }
        } label: {
            Text("Change")
                .font(.footnote.weight(.medium))
                .foregroundStyle(Palette.accent)
                .frame(minHeight: 34)
                .padding(.leading, 40)
        }
        .accessibilityIdentifier("ask.change")
    }

    private func run(_ row: AskRow) {
        switch row.go {
        case .fill(let text):
            words = text
        case .send(let channel, let rule):
            send(channel, rule)
        default:
            nav.then { nav.follow(row.go) }
        }
    }

    private func send(_ channel: String?, _ rule: Rule?) {
        if store.offline {
            store.say(offlineLine())
            return
        }
        let text = words.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let channel else {
            if let id = store.startChat(text) { nav.then { nav.open(.channel(id)) } }
            return
        }
        let done: Bool
        if let rule {
            let rest = store.read(nil) { $0.timeIn(text: text) }?.rest ?? ""
            done = store.tell {
                try $0.schedule(
                    scheduleId: nil, channelId: channel, text: rest.isEmpty ? text : rest, rule: rule,
                    post: true)
            }
        } else {
            done = store.run {
                try $0.write(channelId: channel, text: text, taskId: nil, who: .auto, files: [])
            }
        }
        if done { nav.then { nav.open(.channel(channel)) } }
    }
}

/// A row of Ask or find, and of Recent.
struct AskLine: View {
    let row: AskRow

    var body: some View {
        HStack(spacing: 12) {
            icon.frame(width: 46)
            VStack(alignment: .leading, spacing: 2) {
                Text(row.title)
                    .font(.callout.weight(.medium))
                    .foregroundStyle(Palette.text)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                if !row.detail.isEmpty {
                    Text(row.detail).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
        .contentShape(Rectangle())
    }

    @ViewBuilder private var icon: some View {
        switch row.icon {
        case .find: symbol("magnifyingglass")
        case .send: symbol("arrow.up.circle.fill", Palette.accent)
        case .clock: symbol("clock", Palette.accent)
        case .chat: symbol("bubble.left", Palette.accent)
        case .gear: symbol("gearshape")
        case .place(let place): symbol(place.icon)
        case .emoji(let emoji): Text(emoji).font(.title3)
        case .mark(let mark): MarkView(mark: mark)
        case .tag(let tag): KindTag(tag: tag, kind: Self.kind(tag))
        }
    }

    private func symbol(_ name: String, _ color: Color = Palette.muted) -> some View {
        Image(systemName: name).font(.system(size: 19)).foregroundStyle(color)
    }

    private static func kind(_ tag: String) -> FileKind {
        switch tag {
        case "MD", "TXT", "PDF", "DOC": .document
        case "HTML": .page
        case "CSV", "TSV", "XLS": .table
        case "IMG", "PNG", "JPG", "GIF", "SVG", "WEBP": .picture
        case "VID": .video
        default: .other
        }
    }
}

// MARK: Now

/// A glance: which agents work, what waits, what runs next, and what was open last.
struct NowSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if let now = store.now {
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Text("Now").font(.title2.weight(.bold)).accessibilityAddTraits(.isHeader)
                        // With nothing at work, the card below says what waits.
                        if now.waits == 0 || !now.working.isEmpty {
                            Text(now.line).font(.subheadline).foregroundStyle(Palette.muted)
                        }
                    }
                    .padding(.top, 22)
                    if !now.working.isEmpty {
                        CardList(items: now.working) { WorkLine(row: $0) }
                        if now.moreWorking > 0 { QuietLine("\(now.moreWorking) more") }
                    }
                    if now.waits > 0 { waits(now) }
                    if let next = now.next { NextLine(row: next).cardBack() }
                    if !now.recent.isEmpty {
                        PartHead(title: "Recent")
                        VStack(spacing: 0) {
                            ForEach(Array(now.recent.enumerated()), id: \.offset) { _, row in
                                Button { nav.then { nav.follow(row.go) } } label: { AskLine(row: row) }
                                    .buttonStyle(.plain)
                            }
                        }
                    }
                    AskPill().padding(.top, 12)
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 20)
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("now.sheet")
    }

    private func waits(_ now: NowPage) -> some View {
        Button { nav.then { nav.go(.home) } } label: {
            HStack(spacing: 11) {
                AmberCount(count: Int(now.waits))
                VStack(alignment: .leading, spacing: 2) {
                    Text(now.waits == 1 ? "Waits for you" : "Wait for you")
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(Palette.text)
                    Text(now.waitsFor).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                }
                Spacer(minLength: 4)
                Text("Open").font(.subheadline.weight(.medium)).foregroundStyle(Palette.accent)
            }
            .rowRoom()
            .cardBack(edge: Palette.amberLine.opacity(0.55))
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("now.waits")
    }
}

// MARK: Forms

/// A form: Cancel, its name, and the button that does it.
struct FormSheet<Content: View>: View {
    @Environment(Nav.self) private var nav
    let title: String
    /// The button's word; none when a tap in the form does it.
    var action: String?
    var ready = true
    var run: () -> Void = {}
    @ViewBuilder var content: Content

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                Text(title).font(.headline).accessibilityAddTraits(.isHeader)
                HStack {
                    Button("Cancel") { nav.sheet = nil }
                        .foregroundStyle(Palette.muted)
                        .accessibilityIdentifier("form.cancel")
                    Spacer()
                    if let action {
                        Button(action, action: run)
                            .fontWeight(.semibold)
                            .foregroundStyle(ready ? Palette.accent : Palette.faint)
                            .disabled(!ready)
                            .accessibilityIdentifier("form.save")
                    }
                }
            }
            .frame(minHeight: 44)
            .padding(.horizontal, 18)
            .padding(.top, 14)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) { content }
                    .padding(18)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("form")
    }
}

/// A field with its name over it.
struct Field<Content: View>: View {
    let name: String
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(name).font(.subheadline.weight(.medium)).foregroundStyle(Palette.muted)
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension View {
    /// The box around what is typed or picked in a form.
    func fieldBox() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 46, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.card))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Palette.border))
    }
}

struct ScheduleSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    @State var form: ScheduleForm
    let box: String?

    private static let how = ["Once", "Every day", "Weekdays", "Weekly"]
    private static let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]

    var body: some View {
        FormSheet(
            title: form.scheduleId == nil ? "New schedule" : "Schedule",
            action: form.scheduleId == nil ? "Schedule" : "Save",
            ready: !form.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
            run: save
        ) {
            Field(name: "What should run") {
                TextField("e.g. Make a morning tech digest as a page", text: $form.text, axis: .vertical)
                    .lineLimit(2...6)
                    .fieldBox()
                    .accessibilityIdentifier("schedule.text")
            }
            Field(name: "How often") {
                Picker("How often", selection: $form.how) {
                    ForEach(Array(Self.how.enumerated()), id: \.offset) { index, name in
                        Text(name).tag(UInt32(index))
                    }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("schedule.how")
            }
            if form.how == 0 {
                DatePicker("Day", selection: day, in: Calendar.current.startOfDay(for: .now)..., displayedComponents: .date)
            }
            if form.how == 3 {
                HStack {
                    Text("Day")
                    Spacer()
                    Picker("Day", selection: $form.day) {
                        ForEach(Array(Self.days.enumerated()), id: \.offset) { index, name in
                            Text(name).tag(UInt32(index))
                        }
                    }
                }
            }
            DatePicker("Time", selection: time, displayedComponents: .hourAndMinute)
                .accessibilityIdentifier("schedule.time")
            HStack {
                Text("Channel")
                Spacer()
                Picker("Channel", selection: $form.channelId) {
                    ForEach(store.read([]) { $0.workChannels() }, id: \.id) { Text($0.label).tag($0.id) }
                }
                .accessibilityIdentifier("schedule.channel")
            }
            if let id = form.scheduleId {
                HStack(spacing: 10) {
                    Button("Run now") {
                        if store.tell({ try $0.runSchedule(scheduleId: id) }) { nav.sheet = nil }
                    }
                    .buttonStyle(WideButton())
                    .accessibilityIdentifier("schedule.run")
                    Button("Remove") {
                        if store.tell({ try $0.deleteSchedule(scheduleId: id) }) { nav.sheet = nil }
                    }
                    .buttonStyle(WideButton(look: .danger))
                    .accessibilityIdentifier("schedule.remove")
                }
            }
        }
        .presentationDetents([.large])
    }

    private func save() {
        guard store.tell({ try $0.saveSchedule(form: form, post: box != nil) }) else { return }
        // The words came from a channel's box.
        if let box { store.drafts[box] = nil }
        nav.sheet = nil
    }

    /// The form keeps a day as "2026-12-24".
    private static let format: DateFormatter = {
        let format = DateFormatter()
        format.calendar = Calendar(identifier: .gregorian)
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd"
        return format
    }()

    private var day: Binding<Date> {
        Binding(
            get: { Self.format.date(from: form.date) ?? .now },
            set: { form.date = Self.format.string(from: $0) })
    }

    /// And a time as the minute of the day.
    private var time: Binding<Date> {
        Binding(
            get: {
                let start = Calendar.current.startOfDay(for: .now)
                return Calendar.current.date(
                    bySettingHour: Int(form.minute) / 60, minute: Int(form.minute) % 60, second: 0, of: start)
                    ?? start
            },
            set: { date in
                let at = Calendar.current.dateComponents([.hour, .minute], from: date)
                form.minute = UInt32((at.hour ?? 0) * 60 + (at.minute ?? 0))
            })
    }
}

struct NameSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let node: MenuNode
    @State private var name = ""
    @FocusState private var focused: Bool

    var body: some View {
        FormSheet(
            title: title, action: "Save",
            ready: !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, run: save
        ) {
            Field(name: "Name") {
                TextField("Name", text: $name)
                    .focused($focused)
                    .submitLabel(.done)
                    .onSubmit(save)
                    .fieldBox()
                    .accessibilityIdentifier("name.field")
            }
            if !hint.isEmpty { QuietLine(hint) }
        }
        .onAppear {
            name = store.name(node)
            focused = true
        }
        .presentationDetents([.height(250), .medium])
    }

    private var title: String {
        if case .checkpoint = node { return "Rename the checkpoint" }
        return "Rename"
    }

    private var hint: String {
        switch node {
        case .task: "Your name stays. The agent won't rename it."
        case .artefact: "The ending stays, and links to it follow."
        default: ""
        }
    }

    private func save() {
        if store.tell({ try $0.rename(node: node, name: name) }) { nav.sheet = nil }
    }
}

/// The emoji to pick from, and a box for any other one.
struct EmojiPick: View {
    let on: String
    let pick: (String) -> Void
    @State private var typed = ""

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 7), spacing: 6) {
            ForEach(emojiGrid(), id: \.self) { emoji in
                Button { pick(emoji) } label: {
                    Text(emoji)
                        .font(.title2)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(
                            RoundedRectangle(cornerRadius: 11, style: .continuous)
                                .fill(emoji == on ? Palette.selection : Palette.card))
                        .overlay(
                            RoundedRectangle(cornerRadius: 11, style: .continuous)
                                .strokeBorder(emoji == on ? Palette.accent : Palette.border))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(emoji == on ? .isSelected : [])
                .accessibilityIdentifier("emoji.\(emoji)")
            }
        }
        TextField("Or type one", text: $typed)
            .fieldBox()
            .onChange(of: typed) { _, text in
                if let emoji = cleanEmoji(emoji: text) { pick(emoji) }
            }
            .accessibilityIdentifier("emoji.other")
    }
}

struct EmojiSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let node: MenuNode

    var body: some View {
        FormSheet(title: "Emoji") {
            EmojiPick(on: current) { emoji in
                if store.tell({ try $0.setEmoji(node: node, emoji: emoji) }) { nav.sheet = nil }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private var current: String {
        switch node {
        case .group(let id): store.groups.first { $0.id == id }?.emoji ?? ""
        case .channel(let id): store.channel(id)?.emoji ?? ""
        default: ""
        }
    }
}

/// A list of places; a tap picks one.
struct PickSheet: View {
    let title: String
    let places: [PlaceChoice]
    let pick: (String) -> Void

    var body: some View {
        FormSheet(title: title) {
            CardList(items: places) { place in
                Button { pick(place.id) } label: {
                    HStack {
                        Text(place.label).font(.callout).foregroundStyle(Palette.text).lineLimit(1)
                        Spacer(minLength: 6)
                        if place.here {
                            Image(systemName: "checkmark").foregroundStyle(Palette.accent)
                        }
                    }
                    .rowRoom()
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("pick.\(place.label)")
            }
        }
        .presentationDetents([.medium, .large])
    }
}

struct MoveSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let node: MenuNode

    var body: some View {
        PickSheet(title: "Move to", places: store.read([]) { $0.moveTargets(node: node) }) { target in
            if store.tell({ try $0.moveTo(node: node, target: target) }) { nav.sheet = nil }
        }
    }
}

/// Which channel does what a chat can't.
struct HandOverSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let chat: String
    let message: String

    var body: some View {
        PickSheet(title: "Do it in", places: store.read([]) { $0.workChannels() }) { channel in
            if store.tell({ try $0.takeOffer(chatId: chat, messageId: message, channelId: channel) }) {
                nav.then { nav.open(.channel(channel)) }
            }
        }
    }
}

/// A new channel or group; or a chat that becomes a channel.
struct NewSheet: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channel: Bool
    let group: String?
    let chat: String?
    @State private var name = ""
    @State private var emoji = ""
    @State private var about = ""
    @State private var into = ""
    @FocusState private var focused: Bool

    var body: some View {
        FormSheet(
            title: chat != nil ? "Make it a channel" : channel ? "New channel" : "New group",
            action: chat != nil ? "Make" : "Create",
            ready: !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && (!channel || !into.isEmpty),
            run: create
        ) {
            if chat != nil {
                QuietLine("Everything in this chat comes along.")
            }
            Field(name: "Name") {
                TextField(channel ? "e.g. Garden" : "e.g. Side projects", text: $name)
                    .focused($focused)
                    .fieldBox()
                    .accessibilityIdentifier("new.name")
            }
            if channel {
                Field(name: "What it is for (optional)") {
                    TextField("e.g. Beds, seeds and the watering plan", text: $about, axis: .vertical)
                        .lineLimit(1...3)
                        .fieldBox()
                        .accessibilityIdentifier("new.about")
                }
                HStack {
                    Text("Group")
                    Spacer()
                    Picker("Group", selection: $into) {
                        ForEach(store.groupEdits.filter { !$0.archived }, id: \.id) {
                            Text("\($0.emoji) \($0.name)").tag($0.id)
                        }
                    }
                    .accessibilityIdentifier("new.into")
                }
            }
            Field(name: "Emoji") { EmojiPick(on: emoji) { emoji = $0 } }
        }
        .onAppear {
            into = group ?? store.groupEdits.first { !$0.archived }?.id ?? ""
            emoji = channel ? "📁" : "🗂️"
            if let chat { name = store.name(.channel(chat)) } else { focused = true }
        }
        .presentationDetents([.large])
    }

    private func create() {
        if store.offline {
            store.say(offlineLine())
            return
        }
        let done = store.run {
            if let chat {
                try $0.makeChannel(chatId: chat, groupId: into, name: name, emoji: emoji, description: about)
            } else if channel {
                try $0.addChannel(groupId: into, name: name, emoji: emoji, description: about)
            } else {
                try $0.addGroup(name: name, emoji: emoji)
            }
        }
        if done { nav.sheet = nil }
    }
}
