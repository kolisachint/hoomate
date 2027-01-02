import HoomateCore
import SwiftUI

// A channel's or a chat's page, and the lines of its feed.

struct ChannelView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String
    /// The task that the box answers.
    @State private var replyTo: Reply?
    /// The end of the feed is in view: new lines keep it there.
    @State private var atEnd = true

    var body: some View {
        if let channel = store.channel(channelId), channel.live {
            feed(channel)
                .framed(.channel(channelId)) {
                    MessageBox(
                        to: channel.chat ? .chat(channelId) : .channel(channelId),
                        hint: channel.chat ? "Message" : "Message \(channel.name)", replyTo: $replyTo)
                }
                .channelLinks(channelId, store: store, nav: nav)
        } else {
            PageScroll {
                // A chat that was just started is on its way from the laptop.
                PageHead(title: store.channel(channelId) == nil ? "Opening…" : "Archived")
                OfflineLine()
                if store.channel(channelId) != nil {
                    QuietLine("Restore it in Settings › Channels.")
                }
            }
            .framed(.channel(channelId))
        }
    }

    private func feed(_ channel: ChannelInfo) -> some View {
        let lines = store.read([]) { $0.feed(channelId: channelId) }
        return ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 9) {
                    head(channel)
                    if lines.isEmpty {
                        QuietLine(store.read("") { $0.emptyFeed(chat: channel.chat) }).padding(.top, 8)
                    }
                    ForEach(lines, id: \.id) { line in
                        FeedRow(channelId: channelId, line: line) { task, title in
                            replyTo = Reply(task: task, title: title)
                        }
                    }
                    Color.clear
                        .frame(height: 1)
                        .id("end")
                        .onAppear { atEnd = true }
                        .onDisappear { atEnd = false }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 6)
                .makesRoom(feed: true)
            }
            .scrollDismissesKeyboard(.interactively)
            .onAppear { reader.scrollTo("end", anchor: .bottom) }
            .onChange(of: lines) { old, new in
                guard atEnd || new.count > old.count && isMine(new.last) else { return }
                withAnimation(.easeOut(duration: 0.2)) { reader.scrollTo("end", anchor: .bottom) }
            }
            .onChange(of: nav.typing) { _, typing in
                if typing, atEnd { reader.scrollTo("end", anchor: .bottom) }
            }
            // The box grows with a found time, files or more lines: the last line stays above it.
            .background {
                GeometryReader { space in
                    Color.clear.onChange(of: space.safeAreaInsets.bottom) { old, new in
                        if new > old, atEnd { reader.scrollTo("end", anchor: .bottom) }
                    }
                }
            }
        }
    }

    private func isMine(_ line: FeedLine?) -> Bool {
        if case .you? = line?.kind { return true }
        if case .thinking? = line?.kind { return true }
        return false
    }

    private func head(_ channel: ChannelInfo) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            // A chat's name is its first words, which stand under it, and the bar has it too.
            if !channel.chat {
                PageHead(title: channel.name, emoji: channel.emoji, line: channel.description)
            }
            Button { nav.open(.context(channelId)) } label: {
                Text(channel.contextLine)
                    .font(.subheadline)
                    .foregroundStyle(Palette.accent)
                    .frame(minHeight: 30)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("channel.context")
            OfflineLine()
        }
        .padding(.bottom, 6)
    }
}

/// The task that a channel's box answers.
struct Reply: Equatable {
    let task: String
    let title: String
}

/// One line of a feed.
struct FeedRow: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String
    let line: FeedLine
    /// On a task's own page its card has no reply button.
    var reply: ((String, String) -> Void)?

    init(channelId: String, line: FeedLine, reply: ((String, String) -> Void)? = nil) {
        self.channelId = channelId
        self.line = line
        self.reply = reply
    }

    var body: some View {
        switch line.kind {
        case .time(let text):
            Text(text)
                .font(.caption)
                .foregroundStyle(Palette.faint)
                .frame(maxWidth: .infinity)
                .padding(.top, 10)
        case .you(let text, let to, let files):
            you(text, to, files)
        case .say(let text, let questionId, let pinned, let artefacts, let turn):
            say(text, questionId, pinned, artefacts, turn)
        case .thinking(let moving, let words):
            HStack(spacing: 9) {
                Thinking(moving: moving)
                if !words.isEmpty {
                    Text(words).font(.footnote).foregroundStyle(Palette.muted)
                }
            }
        case .task(let card):
            TaskCardView(card: card, reply: reply)
        case .schedule(let id, let title, let detail):
            schedule(id, title, detail)
        case .offer(let text, let channel, let name, let settled):
            offer(text, channel, name, settled)
        case .fresh(let text, let checkpoint, let see):
            fresh(text, checkpoint, see)
        case .quiet(let text, let task):
            Button { if !task.isEmpty { nav.open(.task(task)) } } label: {
                Text(text)
                    .font(.footnote)
                    .foregroundStyle(Palette.faint)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity, minHeight: 28)
            }
            .buttonStyle(.plain)
            .disabled(task.isEmpty)
        }
    }

    private func you(_ text: String, _ to: String, _ files: [SentFile]) -> some View {
        VStack(alignment: .trailing, spacing: 5) {
            if !text.isEmpty || !to.isEmpty {
                VStack(alignment: .leading, spacing: 2) {
                    if !to.isEmpty {
                        Text("To: \(to)").font(.caption).foregroundStyle(Palette.muted).lineLimit(1)
                    }
                    if !text.isEmpty { Text(text).textSelection(.enabled) }
                }
                .modifier(Bubble(mine: true))
            }
            ForEach(files, id: \.path) { file in
                Button { open(file) } label: {
                    Label(file.name, systemImage: file.picture ? "photo" : "paperclip")
                        .font(.footnote)
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                        .padding(.horizontal, 11)
                        .frame(minHeight: 34)
                        .background(Capsule().fill(Palette.card))
                        .overlay(Capsule().strokeBorder(Palette.border))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("sent.\(file.name)")
            }
        }
        .padding(.leading, 48)
        .frame(maxWidth: .infinity, alignment: .trailing)
    }

    private func open(_ file: SentFile) {
        nav.openFile(file.path, channel: channelId, store: store)
    }

    private func say(
        _ text: String, _ question: String, _ pinned: Bool, _ artefacts: [ArtefactRow], _ turn: Turn?
    ) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            if !text.isEmpty {
                HStack(alignment: .bottom, spacing: 2) {
                    if question.isEmpty {
                        RichText(text: text).modifier(Bubble(mine: false))
                    } else {
                        RichText(text: text)
                            .modifier(Bubble(mine: false))
                            .nodeMenu(.talk(channel: channelId, id: question))
                        PinButton(channelId: channelId, kind: .talk, id: question, on: pinned)
                    }
                }
            }
            if !artefacts.isEmpty { CardList(items: artefacts) { ArtefactLine(row: $0) } }
            if let turn {
                TurnBlock(turn: turn).padding(14).cardBack(edge: Palette.amberLine.opacity(0.55))
            }
        }
        .padding(.trailing, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func schedule(_ id: String, _ title: String, _ detail: String) -> some View {
        Button {
            if let form = store.read(nil, { $0.scheduleEdit(scheduleId: id) }) {
                nav.show(.schedule(form, fromBox: nil))
            }
        } label: {
            HStack(spacing: 11) {
                Image(systemName: "clock").foregroundStyle(Palette.accent)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(Palette.text)
                        .multilineTextAlignment(.leading)
                        .lineLimit(2)
                    Text(detail).font(.footnote).foregroundStyle(Palette.muted)
                }
                Spacer(minLength: 4)
                if !id.isEmpty { Text("Edit").font(.footnote).foregroundStyle(Palette.accent) }
            }
            .rowRoom()
            .cardBack()
        }
        .buttonStyle(.plain)
        .disabled(id.isEmpty)
        .accessibilityIdentifier("feed.schedule")
    }

    private func offer(_ text: String, _ channel: String, _ name: String, _ settled: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            RichText(text: text).modifier(Bubble(mine: false))
            if settled.isEmpty {
                HStack(spacing: 8) {
                    if !channel.isEmpty {
                        Button("Do it in \(name)") {
                            if store.tell({
                                try $0.takeOffer(chatId: channelId, messageId: line.id, channelId: channel)
                            }) { nav.open(.channel(channel)) }
                        }
                        .buttonStyle(WideButton(look: .main))
                    }
                    Button("Another channel") { nav.show(.handOver(chat: channelId, message: line.id)) }
                        .buttonStyle(WideButton())
                }
            } else {
                Text(settled).font(.footnote).foregroundStyle(Palette.faint)
            }
        }
        .padding(.trailing, 24)
    }

    private func fresh(_ text: String, _ checkpoint: String, _ see: Bool) -> some View {
        VStack(spacing: 4) {
            Palette.border.frame(height: 1)
            Text(text)
                .font(.footnote)
                .foregroundStyle(Palette.muted)
                .multilineTextAlignment(.center)
                .padding(.top, 8)
            HStack(spacing: 18) {
                if !checkpoint.isEmpty {
                    WordButton("Go back", id: "fresh.back") {
                        store.tell {
                            try $0.act(node: .checkpoint(channel: channelId, id: checkpoint), action: .goBack)
                        }
                    }
                }
                if see { WordButton("See", id: "fresh.see") { nav.open(.context(channelId)) } }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
    }
}

/// A speech bubble: the person's on the right, the agent's on the left.
struct Bubble: ViewModifier {
    let mine: Bool

    func body(content: Content) -> some View {
        content
            .font(.callout)
            .foregroundStyle(Palette.text)
            .padding(.horizontal, 13)
            .padding(.vertical, 9)
            .background(
                UnevenRoundedRectangle(
                    topLeadingRadius: 17, bottomLeadingRadius: mine ? 17 : 5,
                    bottomTrailingRadius: mine ? 5 : 17, topTrailingRadius: 17, style: .continuous
                )
                .fill(mine ? Palette.selection : Palette.surface))
    }
}

/// Three dots while the agent works out an answer. They move only while it does something.
private struct Thinking: View {
    let moving: Bool
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var on = false

    var body: some View {
        HStack(spacing: 5) {
            ForEach(0..<3, id: \.self) { i in
                Circle()
                    .fill(Palette.muted)
                    .frame(width: 6, height: 6)
                    .opacity(on && moving ? 1 : 0.35)
                    .animation(
                        still || !moving ? nil : Animation.easeInOut(duration: 0.6).repeatForever().delay(Double(i) * 0.18),
                        value: on && moving)
            }
        }
        .modifier(Bubble(mine: false))
        .onAppear { on = !still }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(moving ? "Working on it" : "Waiting for an answer")
    }
}

/// Keeps something in the context when the person starts fresh, or lets it go.
struct PinButton: View {
    @Environment(Store.self) private var store
    let channelId: String
    let kind: ContextKind
    let id: String
    let on: Bool

    var body: some View {
        Button {
            store.tell { try $0.pin(channelId: channelId, kind: kind, id: id, on: !on) }
        } label: {
            Image(systemName: on ? "pin.fill" : "pin")
                .font(.footnote)
                .foregroundStyle(on ? Palette.accent : Palette.faint)
                .frame(width: 36, height: 36)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(on ? "Unpin" : "Pin")
        .accessibilityIdentifier("pin")
    }
}

/// One task in the feed. It changes in place: at work, a question, stopped, or its result.
struct TaskCardView: View {
    @Environment(Nav.self) private var nav
    let card: TaskCard
    let reply: ((String, String) -> Void)?

    var body: some View {
        Group {
            if let turn = card.turn {
                waits(turn)
            } else if card.mark == .working || card.mark == .stuck || card.mark == .inLine {
                works
            } else {
                done
            }
        }
        .nodeMenu(.task(card.taskId))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("task.card")
    }

    private func waits(_ turn: Turn) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 7) {
                Button { nav.open(.task(card.taskId)) } label: {
                    HStack(spacing: 7) {
                        MarkView(mark: card.mark)
                        Text(card.title.isEmpty ? (turn.stopped ? "Stopped" : "Needs you") : card.title)
                            .font(.footnote)
                            .foregroundStyle(Palette.muted)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                    }
                    .frame(minHeight: 32)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("task.open")
                replyButton
            }
            TurnBlock(turn: turn)
        }
        .padding(14)
        .cardBack(edge: turn.stopped ? Palette.border : Palette.amberLine.opacity(0.55))
    }

    private var works: some View {
        Button { nav.open(.task(card.taskId)) } label: {
            HStack(spacing: 12) {
                if card.mark == .inLine {
                    Image(systemName: "clock").foregroundStyle(Palette.faint).frame(width: 21)
                } else {
                    ProgressRing(part: card.progress.part, color: Palette.color(card.live?.alive ?? .working))
                }
                VStack(alignment: .leading, spacing: 2) {
                    if !card.title.isEmpty {
                        Text(card.title)
                            .font(.callout.weight(.semibold))
                            .foregroundStyle(Palette.text)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }
                    Text(card.line)
                        .font(card.title.isEmpty ? .callout : .footnote)
                        .foregroundStyle(card.title.isEmpty ? Palette.text : Palette.muted)
                        .lineLimit(1)
                }
                Spacer(minLength: 4)
                Text(card.progress.short).font(.footnote.monospacedDigit()).foregroundStyle(Palette.faint)
            }
            .rowRoom()
            .cardBack()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("task.open")
    }

    private var done: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(alignment: .bottom, spacing: 0) {
                VStack(alignment: .leading, spacing: 3) {
                    if !card.title.isEmpty { Text(card.title).font(.callout.weight(.semibold)) }
                    RichText(text: card.line)
                }
                .modifier(Bubble(mine: false))
                .contentShape(Rectangle())
                .onTapGesture { nav.open(.task(card.taskId)) }
                .accessibilityAddTraits(.isButton)
                .accessibilityIdentifier("task.open")
                replyButton
            }
            if !card.artefacts.isEmpty { CardList(items: card.artefacts) { ArtefactLine(row: $0) } }
        }
        .padding(.trailing, 12)
    }

    @ViewBuilder private var replyButton: some View {
        if let reply {
            Button { reply(card.taskId, card.title.isEmpty ? "this task" : card.title) } label: {
                Image(systemName: "arrowshape.turn.up.left")
                    .font(.footnote)
                    .foregroundStyle(Palette.faint)
                    .frame(width: 36, height: 36)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Reply to this task")
            .accessibilityIdentifier("task.reply")
        }
    }
}
