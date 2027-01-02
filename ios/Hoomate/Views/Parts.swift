import HoomateCore
import SwiftUI
import UIKit

// The small pieces the pages share.

extension PlaceId {
    var icon: String {
        switch self {
        case .home: "house"
        case .chat: "bubble.left"
        case .channels: "square.grid.2x2"
        case .artefacts: "doc.on.doc"
        case .scheduled: "clock"
        }
    }

    var name: String { placeName(place: self) }
}

// MARK: Marks

/// How many things wait on the person.
struct AmberCount: View {
    let count: Int

    var body: some View {
        Text("\(count)")
            .font(.footnote.weight(.semibold).monospacedDigit())
            .foregroundStyle(Palette.amber)
            .padding(.horizontal, 7)
            .frame(minWidth: 22, minHeight: 22)
            .background(Capsule().fill(Palette.amberSoft))
            .accessibilityLabel(count == 1 ? "1 needs you" : "\(count) need you")
    }
}

/// New, not seen yet.
struct NewDot: View {
    var body: some View {
        Circle()
            .fill(Palette.accent)
            .frame(width: 8, height: 8)
            .accessibilityLabel("New")
    }
}

/// A ring that fills with the steps done.
struct ProgressRing: View {
    let part: Double
    var size: CGFloat = 21
    var line: CGFloat = 2.6
    var color: Color = Palette.accent

    var body: some View {
        ZStack {
            Circle().stroke(Palette.border, lineWidth: line)
            Circle()
                .trim(from: 0, to: max(0.04, min(part, 1)))
                .stroke(color, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

extension StepProgress {
    var part: Double { total == 0 ? 0 : Double(done) / Double(total) }
    /// "2/3"; empty without steps.
    var short: String { total == 0 ? "" : "\(done)/\(total)" }
}

/// A state: its emoji, or a dot (Settings › Appearance).
struct MarkView: View {
    @Environment(Store.self) private var store
    let mark: StateMark

    var body: some View {
        if store.useEmoji {
            Text(markEmoji(mark: mark))
                .font(.footnote)
                .opacity(mark == .finished ? 0.5 : 1)
                .accessibilityHidden(true)
        } else {
            Circle()
                .fill(Palette.color(mark))
                .frame(width: 9, height: 9)
                .accessibilityHidden(true)
        }
    }
}

/// An artefact's kind in a few letters: MD, HTML, CSV.
struct KindTag: View {
    let tag: String
    let kind: FileKind

    var body: some View {
        let color = Palette.color(kind)
        Text(tag)
            .font(.system(.caption2, design: .monospaced).weight(.bold))
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .foregroundStyle(color)
            .padding(.horizontal, 5)
            .frame(width: 46, height: 24)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(color.opacity(0.12)))
            .accessibilityHidden(true)
    }
}

// MARK: Lists and headings

/// The big name at the top of a page, with what is beside it.
struct PageHead<Beside: View>: View {
    let title: String
    var emoji = ""
    var line = ""
    /// A task's or an artefact's own long name.
    var small = false
    @ViewBuilder var beside: Beside

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    if !emoji.isEmpty { Text(emoji).font(.title2) }
                    Text(title)
                        .font(small ? .title2.weight(.bold) : .largeTitle.weight(.bold))
                        .foregroundStyle(Palette.text)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("page.title")
                }
                if !line.isEmpty {
                    Text(line).font(.subheadline).foregroundStyle(Palette.muted)
                }
            }
            Spacer(minLength: 0)
            beside
        }
        .padding(.top, 10)
        .padding(.bottom, 6)
    }
}

extension PageHead where Beside == EmptyView {
    init(title: String, emoji: String = "", line: String = "", small: Bool = false) {
        self.init(title: title, emoji: emoji, line: line, small: small) { EmptyView() }
    }
}

/// A round button beside a page's name.
struct HeadButton: View {
    let icon: String
    let label: String
    let id: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.title3)
                .foregroundStyle(Palette.text)
                .frame(width: 44, height: 44)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
    }
}

/// A part of a page: its heading, and what is beside it.
struct PartHead<Beside: View>: View {
    let title: String
    var count: Int?
    @ViewBuilder var beside: Beside

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Palette.muted)
                .accessibilityAddTraits(.isHeader)
            if let count {
                Text("\(count)").font(.subheadline).foregroundStyle(Palette.faint)
            }
            Spacer(minLength: 8)
            beside
        }
        .padding(.top, 22)
        .padding(.bottom, 2)
    }
}

extension PartHead where Beside == EmptyView {
    init(title: String, count: Int? = nil) {
        self.init(title: title, count: count) { EmptyView() }
    }
}

/// Rows in one card with hairlines between them.
struct CardList<Item: Hashable, Row: View>: View {
    let items: [Item]
    @ViewBuilder let row: (Item) -> Row

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.element) { index, item in
                if index > 0 { Hairline() }
                row(item)
            }
        }
        .cardBack()
    }
}

struct Hairline: View {
    var body: some View {
        Palette.border.frame(height: 1).padding(.leading, 14)
    }
}

extension View {
    /// The card behind a list or a block.
    func cardBack(edge: Color = Palette.border, radius: CGFloat = 16) -> some View {
        background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(Palette.card))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(edge))
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
    }

    /// The room a row in a card has.
    func rowRoom() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 11)
            .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
            .contentShape(Rectangle())
    }
}

/// A quiet line in a card, or on an empty page.
struct QuietLine: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.subheadline)
            .foregroundStyle(Palette.muted)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A button in words, in the accent.
struct WordButton: View {
    let title: String
    let id: String
    let action: () -> Void

    init(_ title: String, id: String, action: @escaping () -> Void) {
        self.title = title
        self.id = id
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Palette.accent)
                .frame(minHeight: 32)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }
}

/// The wide buttons in cards and forms.
struct WideButton: ButtonStyle {
    enum Look { case main, plain, danger }
    var look: Look = .plain
    var wide = true
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.callout.weight(.semibold))
            .lineLimit(1)
            .minimumScaleFactor(0.75)
            .foregroundStyle(look == .main ? Palette.onAccent : look == .danger ? Palette.red : Palette.text)
            .padding(.horizontal, 14)
            .frame(maxWidth: wide ? .infinity : nil, minHeight: 44)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(look == .main ? Palette.accent : Palette.card))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(look == .main ? Color.clear : Palette.border))
            .opacity(enabled ? (configuration.isPressed ? 0.7 : 1) : 0.45)
            .contentShape(Rectangle())
    }
}

// MARK: Rows

/// An artefact in a list: its kind, its name and where it is from.
struct ArtefactLine: View {
    @Environment(Nav.self) private var nav
    let row: ArtefactRow
    /// The ⋯ with its menu.
    var more = false

    var body: some View {
        HStack(spacing: 0) {
            Button { nav.open(.artefact(row.id)) } label: {
                HStack(spacing: 12) {
                    KindTag(tag: row.tag, kind: row.kind)
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text(row.name)
                                .font(.callout.weight(.medium))
                                .foregroundStyle(Palette.text)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            if row.fresh { NewDot() }
                        }
                        if !row.detail.isEmpty {
                            Text(row.detail)
                                .font(.footnote)
                                .foregroundStyle(Palette.muted)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    if !more { Chevron() }
                }
                .rowRoom()
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("row.artefact.\(row.name)")
            if more { MoreButton(node: .artefact(row.id)) }
        }
        .nodeMenu(.artefact(row.id))
    }
}

struct Chevron: View {
    var body: some View {
        Image(systemName: "chevron.right")
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Palette.faint)
            .accessibilityHidden(true)
    }
}

/// An agent at work: a ring with how far it is, the task, and its channel.
struct WorkLine: View {
    @Environment(Nav.self) private var nav
    let row: WorkRow

    var body: some View {
        Button { nav.open(.task(row.taskId)) } label: {
            HStack(spacing: 11) {
                if row.inLine {
                    Image(systemName: "clock").foregroundStyle(Palette.faint).frame(width: 21)
                } else {
                    ProgressRing(part: row.progress.part, color: Palette.color(row.live?.alive ?? .working))
                }
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.title)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                    if !row.step.isEmpty {
                        Text(row.step).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                Text("\(row.channelEmoji) \(row.progress.short)")
                    .font(.footnote.monospacedDigit())
                    .foregroundStyle(Palette.muted)
            }
            .rowRoom()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("work.\(row.taskId)")
    }
}

/// A schedule in one line: what runs, and when next.
struct NextLine: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let row: ScheduleRow

    var body: some View {
        Button {
            if let form = store.read(nil, { $0.scheduleEdit(scheduleId: row.id) }) {
                nav.show(.schedule(form, fromBox: nil))
            }
        } label: {
            HStack(spacing: 11) {
                Image(systemName: "clock").foregroundStyle(Palette.faint).frame(width: 21)
                Text(row.title)
                    .font(.callout.weight(.medium))
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Text(row.next).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
            }
            .rowRoom()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("next.\(row.id)")
    }
}

/// A decision that was made: the answer, and what it was about.
struct DecisionLine: View {
    @Environment(Nav.self) private var nav
    let decision: Decision
    var withTask = false

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 9) {
            Image(systemName: "checkmark")
                .font(.footnote.weight(.bold))
                .foregroundStyle(Palette.green)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(decision.answer).font(.subheadline.weight(.medium)).foregroundStyle(Palette.text)
                if !decision.question.isEmpty {
                    Text(decision.question).font(.footnote).foregroundStyle(Palette.muted)
                }
                if withTask, let id = decision.taskId {
                    Button { nav.open(.task(id)) } label: {
                        Text("\(decision.channelEmoji) \(decision.taskTitle)")
                            .font(.footnote)
                            .foregroundStyle(Palette.accent)
                            .lineLimit(1)
                    }
                    .buttonStyle(.plain)
                }
            }
            Spacer(minLength: 4)
            Text(decision.age).font(.footnote).foregroundStyle(Palette.faint)
        }
        .padding(.vertical, 6)
    }
}

// MARK: What waits on the person

/// A question with its answers, or a stop with its actions. Everything the person needs to decide
/// is in it; the command or the files stay behind Show details.
struct TurnBlock: View {
    @Environment(Store.self) private var store
    let turn: Turn
    @State private var details = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(turn.question)
                .font(.headline)
                .foregroundStyle(Palette.text)
                .fixedSize(horizontal: false, vertical: true)
            if !turn.detail.isEmpty {
                WordButton(details ? "Hide details" : "Show details", id: "turn.details") {
                    details.toggle()
                }
                if details {
                    Text(turn.detail)
                        .font(.system(.footnote, design: .monospaced))
                        .foregroundStyle(Palette.text)
                        .textSelection(.enabled)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.panel))
                }
            }
            if turn.stopped {
                stopActions
            } else if turn.approval {
                approval
            } else {
                answers
            }
        }
    }

    private var stopActions: some View {
        VStack(spacing: 8) {
            Button("Resume") { act(.resume) }.buttonStyle(WideButton(look: .main))
            HStack(spacing: 8) {
                Button("Start again") { act(.restart) }.buttonStyle(WideButton())
                Button("Drop it") { act(.drop) }.buttonStyle(WideButton(look: .danger))
            }
        }
    }

    private func act(_ action: MenuAction) {
        guard let id = turn.taskId else { return }
        store.tell { try $0.act(node: .task(id), action: action) }
    }

    /// Approve is as wide as the card; the others share a line.
    private var approval: some View {
        VStack(spacing: 8) {
            if let first = turn.choices.first {
                Button(first.label) { store.answer(turn, first) }
                    .buttonStyle(WideButton(look: .main))
                    .accessibilityIdentifier("turn.first")
            }
            HStack(spacing: 8) {
                ForEach(Array(turn.choices.dropFirst()), id: \.id) { choice in
                    Button(choice.label) { store.answer(turn, choice) }
                        .buttonStyle(WideButton(look: choice.danger ? .danger : .plain))
                }
            }
        }
    }

    private var answers: some View {
        VStack(spacing: 8) {
            ForEach(turn.choices, id: \.id) { choice in
                Button { store.answer(turn, choice) } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text(choice.label)
                                .font(.callout.weight(.semibold))
                                .foregroundStyle(choice.danger ? Palette.red : Palette.text)
                                .multilineTextAlignment(.leading)
                            Spacer(minLength: 6)
                            if choice.suggested {
                                Text("Suggested").font(.caption.weight(.semibold)).foregroundStyle(Palette.accent)
                            }
                        }
                        if !choice.detail.isEmpty {
                            Text(choice.detail)
                                .font(.footnote)
                                .foregroundStyle(Palette.muted)
                                .multilineTextAlignment(.leading)
                        }
                    }
                    .padding(.horizontal, 13)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.bg))
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(choice.suggested ? Palette.accent : Palette.border))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }
}

// MARK: Menus

/// The lines of a thing's own menu, for its ⋯ and for a long press. What each line may do is the
/// core's; the lines that open a page or a form are done here.
struct NodeLines: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let node: MenuNode

    var body: some View {
        let lines = store.menu(node)
        ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
            if line.lineAbove { Divider() }
            Button(role: line.danger ? .destructive : nil) {
                run(line.action)
            } label: {
                Label(line.label, systemImage: line.action.icon)
            }
            .disabled(!line.enabled)
        }
    }

    private func run(_ action: MenuAction) {
        switch (action, node) {
        case (.rename, _): nav.show(.name(node))
        case (.changeEmoji, _): nav.show(.emoji(node))
        case (.moveTo, _): nav.show(.move(node))
        case (.newChannel, .group(let id)): nav.show(.newChannel(group: id, chat: nil))
        case (.makeChannel, .channel(let id)): nav.show(.newChannel(group: nil, chat: id))
        case (.settings, .channel(let id)): nav.open(.channelSettings(id))
        case (.context, .channel(let id)): nav.open(.context(id))
        case (.artefacts, .channel(let id)): nav.open(.files(id))
        case (.openTask, .artefact(let id)):
            if let task = store.artefact(id)?.taskId { nav.open(.task(task)) }
        case (.repeat, .task(let id)): repeatTask(id)
        case (.copySession, .task(let id)):
            if let line = store.task(id)?.session { copy(line) }
        case (.copyText, .talk(let channel, let id)):
            if let text = store.read(nil, { $0.answerText(channelId: channel, questionId: id) }) {
                copy(text)
            }
        case (.copyText, .artefact(let id)):
            // The text is here while the artefact is open; elsewhere open it first.
            if let info = store.artefact(id), let doc = store.document,
               doc.channel == info.channelId, doc.path == info.path, let text = doc.text {
                copy(text)
            } else {
                nav.open(.artefact(id))
            }
        case (.saveCopy, .artefact(let id)): store.take(id, to: .files)
        case (.share, .artefact(let id)): store.take(id, to: .share)
        case (.branch, .checkpoint(let channel, let id)):
            var chat: String?
            store.run { chat = try $0.branch(channelId: channel, checkpointId: id) }
            if let chat { nav.open(.channel(chat)) }
        case (.archive, .channel), (.delete, .channel):
            if store.tell({ try $0.act(node: node, action: action) }), nav.path.last == nodePage {
                nav.back()
            }
        case (.removeArtefact, .artefact):
            if store.tell({ try $0.act(node: node, action: action) }), nav.path.last == nodePage {
                nav.back()
            }
        default:
            store.tell { try $0.act(node: node, action: action) }
        }
    }

    private var nodePage: Page? {
        switch node {
        case .channel(let id): .channel(id)
        case .artefact(let id): .artefact(id)
        case .task(let id): .task(id)
        default: nil
        }
    }

    private func copy(_ text: String) {
        UIPasteboard.general.string = text
        store.say("Copied.")
    }

    private func repeatTask(_ id: String) {
        guard let task = store.task(id) else { return }
        // The person's own words for it, else its title.
        var words = task.title
        for line in task.messages {
            if case .you(let text, _, _) = line.kind, !text.isEmpty {
                words = text
                break
            }
        }
        let form = store.read(nil) {
            Optional($0.scheduleForm(text: words, channelId: task.channelId, rule: nil))
        }
        if let form { nav.show(.schedule(form, fromBox: nil)) }
    }
}

extension MenuAction {
    var icon: String {
        switch self {
        case .rename: "pencil"
        case .changeEmoji: "face.smiling"
        case .newChannel: "plus.bubble"
        case .settings: "gearshape"
        case .moveUp: "arrow.up"
        case .moveDown: "arrow.down"
        case .moveTo: "folder"
        case .remove, .delete, .deleteCheckpoint, .removeArtefact, .drop: "trash"
        case .archive: "archivebox"
        case .startFresh: "sparkles"
        case .context: "square.stack.3d.up"
        case .saveCheckpoint: "bookmark"
        case .artefacts: "doc.on.doc"
        case .makeChannel: "square.grid.2x2"
        case .stop: "stop.circle"
        case .resume: "play"
        case .check: "waveform.path.ecg"
        case .restart: "arrow.clockwise"
        case .repeat: "clock.arrow.circlepath"
        case .copySession: "terminal"
        case .pin: "pin"
        case .unpin: "pin.slash"
        case .forget: "minus.circle"
        case .putBack, .goBack: "arrow.uturn.backward"
        case .openTask: "checklist"
        case .copyText: "doc.on.clipboard"
        case .saveCopy: "folder.badge.plus"
        case .share: "square.and.arrow.up"
        case .branch: "arrow.triangle.branch"
        }
    }
}

/// The ⋯ of a row.
struct MoreButton: View {
    let node: MenuNode

    var body: some View {
        Menu {
            NodeLines(node: node)
        } label: {
            Image(systemName: "ellipsis")
                .foregroundStyle(Palette.muted)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("Actions")
        .accessibilityIdentifier("more")
    }
}

extension View {
    /// A long press opens the thing's menu.
    func nodeMenu(_ node: MenuNode) -> some View {
        contextMenu { NodeLines(node: node) }
    }
}

// MARK: Words

/// An agent's words, drawn: paragraphs, lists, headings, code, bold and links.
struct RichText: View {
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            ForEach(Array(richLines(text: text).enumerated()), id: \.offset) { index, line in
                row(line)
                    .padding(.leading, CGFloat(line.depth) * 16)
                    .padding(.top, line.gap && index > 0 ? 6 : 0)
            }
        }
        .foregroundStyle(Palette.text)
        .textSelection(.enabled)
    }

    @ViewBuilder private func row(_ line: RichLine) -> some View {
        switch line.kind {
        case .text, .number:
            Text(words(line.spans))
        case .heading:
            Text(words(line.spans)).fontWeight(.bold)
        case .bullet:
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                Text("•").foregroundStyle(Palette.muted)
                Text(words(line.spans))
            }
        case .code:
            Text(line.spans.map(\.text).joined())
                .font(.system(.footnote, design: .monospaced))
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Palette.panel)
        }
    }

    private func words(_ spans: [RichSpan]) -> AttributedString {
        var out = AttributedString()
        for span in spans {
            var part = AttributedString(span.text)
            var intent: InlinePresentationIntent = []
            if span.bold { intent.insert(.stronglyEmphasized) }
            if span.code { intent.insert(.code) }
            if !intent.isEmpty { part.inlinePresentationIntent = intent }
            if !span.link.isEmpty, let url = Store.url(span.link) {
                part.link = url
            }
            out += part
        }
        return out
    }
}

extension Store {
    /// A link's address; a path in the channel's folder gets a scheme of its own.
    nonisolated static func url(_ link: String) -> URL? {
        if link.contains("://") || link.hasPrefix("mailto:") { return URL(string: link) }
        var parts = URLComponents()
        parts.scheme = "hoomate-file"
        parts.path = "/" + link
        return parts.url
    }
}

extension View {
    /// Links in a channel's words: a path opens the file in the app, the rest goes to the system.
    func channelLinks(_ channelId: String, store: Store, nav: Nav) -> some View {
        environment(\.openURL, OpenURLAction { url in
            guard url.scheme == "hoomate-file" else { return .systemAction }
            let path = String(url.path.dropFirst())
            nav.openFile(path, channel: channelId, store: store)
            return .handled
        })
    }
}
