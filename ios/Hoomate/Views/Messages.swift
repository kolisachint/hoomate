import HoomateCore
import InkunoMarkdown
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// What a feed row needs to act: open a task, reply to it, answer an ask.
struct FeedActions {
    var openTask: (String) -> Void
    var replyTo: (String) -> Void
    /// Opens a result file in the viewer: the channel whose folder holds it, and the file.
    var openDocument: (String, DocumentInfo) -> Void
}

/// One feed message, as the v2 prototype draws it: the channel agent's messages and items on the
/// left under its avatar, the person's on the right, activity small and grey.
struct FeedRow: View {
    @Environment(Store.self) private var store
    let channelId: String
    let channelName: String
    let channelEmoji: String
    /// "Garden agent", from the shared words.
    let agentName: String
    /// "in 🌱 Garden", shown when `showChannel`.
    let place: String
    let message: MessageInfo
    /// In Home, rows from other channels say where they came from.
    var showChannel = false
    /// An activity line inside an unfolded "▸ Activity" run: "✓ Ran the tests", as on the Mac.
    var inFold = false
    let actions: FeedActions

    var body: some View {
        if let item = message.item {
            AgentBlock(
                emoji: channelEmoji, name: agentName, at: message.atMs,
                place: showChannel ? place : nil, event: eventHead(item),
                openTask: actions.openTask
            ) {
                ItemBody(channelId: channelId, message: message, item: item, actions: actions)
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("item.\(message.id)")
        } else {
            switch message.writer {
            case .activity:
                Text(inFold ? activityLine(text: message.text) : message.text)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, 4)
            case .you:
                YouBubble(message: message) { actions.openDocument(channelId, $0) }
            case .coordinator, .worker:
                VStack(alignment: .leading, spacing: 6) {
                    if showChannel {
                        Text(place).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    AgentBubble(message: message) { actions.openDocument(channelId, $0) }
                    if let id = message.taskId, let task = store.task(id) {
                        TaskLink(task: task) { actions.openTask(id) }
                    }
                }
            }
        }
    }

    /// The item's word ("🙋 Needs you", "✅ Done", "⏸️ Stopped", "🙋 Asked"), the same as on the Mac.
    private func eventHead(_ item: ItemInfo) -> EventHead {
        EventHead(
            word: itemWord(kind: item.kind, settled: item.settled != nil, emoji: store.useEmoji),
            task: message.taskId.flatMap { store.task($0) }
        )
    }
}

struct EventHead {
    let word: String
    let task: TaskInfo?
}

/// An item card's head, as v6.2 draws it on the phone: no avatar and no agent name, only "in
/// 🌱 Garden" (Home, Needs you), the state word, the task's title and the time; then its content.
/// `name` is kept for the callers; the card no longer shows it.
struct AgentBlock<Content: View>: View {
    let emoji: String
    let name: String
    let at: Int64
    var place: String?
    var event: EventHead?
    var openTask: (String) -> Void = { _ in }
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            header
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            if let place {
                Text(place).lineLimit(1)
                if event != nil { Text("·") }
            }
            if let event {
                Text(event.word).lineLimit(1)
                if let task = event.task {
                    Text("·")
                    Button { openTask(task.id) } label: {
                        Text(task.title)
                            .underline(true, color: Palette.border)
                            .foregroundColor(.primary)
                            .lineLimit(1)
                    }
                    .buttonStyle(.plain)
                    .layoutPriority(1)
                }
            }
            Text(ago(thenMs: at, nowMs: Store.nowMs))
                .font(.caption2)
                .foregroundStyle(Palette.faint)
                .layoutPriority(2)
            Spacer(minLength: 0)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
    }
}

/// An item's body: the ask with its buttons, the result with its documents and Close, or the
/// stop with Resume and Restart. Then the settled line, and ↩ Reply and Details ›.
private struct ItemBody: View {
    @Environment(Store.self) private var store
    let channelId: String
    let message: MessageInfo
    let item: ItemInfo
    let actions: FeedActions
    @ScaledMetric(relativeTo: .subheadline) private var boxPadH: CGFloat = 11
    @ScaledMetric(relativeTo: .subheadline) private var boxPadV: CGFloat = 9
    @ScaledMetric(relativeTo: .subheadline) private var boxRadius: CGFloat = 10

    var body: some View {
        let task = message.taskId.flatMap { store.task($0) }
        // Once acted on, the item is one line, as on the Mac: its head and what came of it.
        if item.settled == nil {
        VStack(alignment: .leading, spacing: 8) {
            switch item.kind {
            case .ask:
                if let ask = item.ask {
                    AskBlock(ask: ask, live: item.live) { option in
                        if let id = message.taskId {
                            store.answer(task: id, ask: ask.id, option: option)
                        } else {
                            store.answerChannel(channelId, ask: ask.id, option: option)
                        }
                    }
                } else {
                    Text(message.text)
                }
            case .result:
                Text(message.text).textSelection(.enabled)
                // In Home and Needs you the item is another channel's: its files are there.
                DocumentChips(documents: item.documents) {
                    actions.openDocument(task?.channelId ?? channelId, $0)
                }
                if item.live, let id = message.taskId {
                    Button("✅ Close task") { store.close(id) }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("item.close")
                }
            case .stop:
                Text(message.text)
                if item.live, let id = message.taskId {
                    HStack {
                        Button("Resume") { store.resume(id) }
                            .buttonStyle(.borderedProminent)
                        Button("Restart") { store.restart(id) }
                            .buttonStyle(.bordered)
                    }
                }
            }
        }
        .font(.subheadline)
        .padding(.horizontal, boxPadH)
        .padding(.vertical, boxPadV)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: boxRadius, style: .continuous)
                .fill(item.kind == .ask ? Palette.amberSoft : Palette.panel)
        )
        }
        if let settled = item.settled {
            Text(settled)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("item.settled")
        }
        if let id = message.taskId {
            HStack(spacing: 16) {
                if task?.closed != true, item.settled == nil {
                    Button { actions.replyTo(id) } label: {
                        Label("Reply", systemImage: "arrowshape.turn.up.left")
                    }
                }
                Button("Details ›") { actions.openTask(id) }
            }
            .font(.footnote)
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
    }
}

/// An ask: 🔐 an approval with its full-width buttons, or ❓ a question with numbered options,
/// the suggested one marked. Without `live` only the question shows. The raw detail (the command
/// or the files) stays behind Show details ›, closed by default.
struct AskBlock: View {
    let ask: AskInfo
    var live = true
    let answer: (String) -> Void
    @State private var showsDetail = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(ask.approval ? "🔐" : "❓") \(ask.question)")
                .font(.subheadline.weight(.semibold))
            if !ask.detail.isEmpty {
                Button(showsDetail ? "Hide details" : "Show details ›") { showsDetail.toggle() }
                    .font(.footnote.weight(.medium))
                    .buttonStyle(.plain)
                    .foregroundStyle(Palette.accent)
                    .accessibilityIdentifier("ask.details")
                if showsDetail {
                    Text(ask.detail)
                        .font(.system(.caption, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 7)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(Palette.bg))
                        .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Palette.border))
                }
            }
            if live {
                ForEach(Array(ask.options.enumerated()), id: \.element.id) { index, option in
                    if ask.approval {
                        approvalButton(option)
                    } else {
                        optionButton(index + 1, option)
                    }
                }
            }
        }
        .accessibilityIdentifier("task.ask")
    }

    @ViewBuilder private func approvalButton(_ option: AnswerButton) -> some View {
        let label = Text(option.label)
            .font(.subheadline.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 30)
        switch option.style {
        case .primary:
            Button { answer(option.id) } label: { label.foregroundStyle(Palette.onAccent) }
                .buttonStyle(.borderedProminent)
        case .danger:
            Button(role: .destructive) { answer(option.id) } label: { label }.buttonStyle(.bordered)
        case .default:
            Button { answer(option.id) } label: { label }.buttonStyle(.bordered)
        }
    }

    private func optionButton(_ number: Int, _ option: AnswerButton) -> some View {
        Button { answer(option.id) } label: {
            HStack(spacing: 10) {
                Text("\(number)")
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(Palette.faint)
                    .frame(minWidth: 18, minHeight: 18)
                    .background(RoundedRectangle(cornerRadius: 4).strokeBorder(Palette.border))
                Text(option.label)
                    .font(.subheadline.weight(.semibold))
                    .multilineTextAlignment(.leading)
                Spacer(minLength: 4)
                if option.style == .primary {
                    Text("Suggested")
                        .font(.caption2.weight(.bold))
                        .textCase(.uppercase)
                        .foregroundStyle(Palette.accent)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, minHeight: 44)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.bg))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Palette.border))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(option.style == .primary ? "\(option.label), suggested" : option.label)
    }
}

/// Lays the subviews out in rows that wrap, as the prototype's .chips (flex-wrap, 6 pt gaps). Each
/// row is as wide as its items; `trailing` lines the rows up on the right. iOS 16's Layout, so the
/// chips wrap on the phone's width instead of scrolling sideways.
struct WrapLayout: Layout {
    var spacing: CGFloat = 6
    var trailing = false

    private struct Row {
        var indices: [Int] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func rows(_ subviews: Subviews, within width: CGFloat) -> [Row] {
        var rows: [Row] = []
        var current = Row()
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(ProposedViewSize(width: width, height: nil))
            if !current.indices.isEmpty, current.width + spacing + size.width > width {
                rows.append(current)
                current = Row()
            }
            current.width += current.indices.isEmpty ? size.width : spacing + size.width
            current.height = max(current.height, size.height)
            current.indices.append(index)
        }
        if !current.indices.isEmpty { rows.append(current) }
        return rows
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = self.rows(subviews, within: proposal.width ?? .infinity)
        // Fills the width it is offered, as the scroll view did; the rows line up inside it.
        let widest = rows.map(\.width).max() ?? 0
        let width = proposal.width.map { $0.isFinite ? $0 : widest } ?? widest
        let height = rows.reduce(0) { $0 + $1.height } + spacing * CGFloat(max(rows.count - 1, 0))
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for row in rows(subviews, within: bounds.width) {
            var x = trailing ? bounds.maxX - row.width : bounds.minX
            for index in row.indices {
                let size = subviews[index].sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
                subviews[index].place(
                    at: CGPoint(x: x, y: y + (row.height - size.height) / 2),
                    anchor: .topLeading,
                    proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += row.height + spacing
        }
    }
}

/// A result's files, or the files the person sent, one chip each (📄 and the title); a tap opens
/// it in the viewer. A small box with a hairline, as the prototype's .chip; it grows with the text
/// size and wraps onto more lines. `trailing` lines the chips up on the right, under the person's
/// own bubble.
struct DocumentChips: View {
    let documents: [DocumentInfo]
    var trailing = false
    let open: (DocumentInfo) -> Void
    @ScaledMetric(relativeTo: .footnote) private var height: CGFloat = 30
    @ScaledMetric(relativeTo: .footnote) private var radius: CGFloat = 7

    var body: some View {
        if !documents.isEmpty {
            WrapLayout(spacing: 6, trailing: trailing) {
                ForEach(documents, id: \.path) { doc in
                    Button { open(doc) } label: {
                        HStack(spacing: 5) {
                            Text("📄")
                            Text(doc.title).lineLimit(1)
                        }
                        .font(.footnote)
                        .foregroundStyle(.primary)
                        .padding(.horizontal, 9)
                        .frame(minHeight: height)
                        .background(
                            RoundedRectangle(cornerRadius: radius, style: .continuous)
                                .fill(Palette.bg))
                        .overlay(
                            RoundedRectangle(cornerRadius: radius, style: .continuous)
                                .strokeBorder(Palette.border))
                        .contentShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("document.chip.\(doc.path)")
                }
            }
            // A container: the chips keep their own identifiers, not this one.
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("documents")
        }
    }
}

/// A task named under an agent message: its state emoji and title.
struct TaskLink: View {
    let task: TaskInfo
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            // As on the Mac: the state, the title, what it is doing now, then its steps. The state
            // and the steps keep their width; the title cuts, and the status wraps under it.
            HStack(alignment: .top, spacing: 6) {
                Text(task.stateEmoji)
                    .fixedSize()
                    .opacity(task.closed ? 0.5 : 1)
                VStack(alignment: .leading, spacing: 1) {
                    Text(task.title).fontWeight(.semibold).lineLimit(1)
                    if !task.line.isEmpty {
                        Text("· \(task.line)")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 4)
                if let steps = task.stepsShort {
                    Text("\(steps) ›")
                        .font(.caption)
                        .foregroundStyle(Palette.faint)
                        .lineLimit(1)
                        .fixedSize()
                }
            }
            .font(.subheadline)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 11, style: .continuous).fill(Palette.bg))
            .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(Palette.border))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("card.\(task.id)")
    }
}

/// The person's message, on the right in the accent-tinted bubble (its tail corner bottom right);
/// "↳ to 🔄 Task" small at its top when it went to a task. The files sent with it as chips under
/// it, then the time. At most 80% of the screen wide.
private struct YouBubble: View {
    @Environment(Store.self) private var store
    let message: MessageInfo
    /// Opens a file sent with the message, from the channel's folder.
    let open: (DocumentInfo) -> Void
    /// "↳ to 🔄 Task" on it; not in the task's own thread.
    var showsTask = true

    var body: some View {
        let task = showsTask ? message.taskId.flatMap { store.task($0) } : nil
        VStack(alignment: .trailing, spacing: 0) {
            if !message.text.isEmpty || task != nil {
                VStack(alignment: .leading, spacing: 2) {
                    if let task {
                        Text("↳ to \(task.stateEmoji) \(task.title)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if !message.text.isEmpty {
                        Text(message.text)
                            .foregroundStyle(.primary)
                            .textSelection(.enabled)
                    }
                }
                .bubble(mine: true)
            }
            if !message.attachments.isEmpty {
                DocumentChips(documents: message.attachments, trailing: true, open: open)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 4)
            }
            BubbleTime(at: message.atMs)
        }
        .messageColumn(mine: true)
    }
}

/// An agent's words (the channel agent's or a worker's), on the left in a plain grey bubble with
/// no name and no avatar (its tail corner bottom left): the short reply as the core cuts it (five
/// lines at most, list items as bullets), "More ›" when some was left out, the files it made as
/// chips under it, then the time. At most 80% of the screen wide.
struct AgentBubble: View {
    let message: MessageInfo
    /// Opens a file the agent made.
    let open: (DocumentInfo) -> Void
    @State private var readingAll = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(message.short.enumerated()), id: \.offset) { _, line in
                    if line.bullet {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text("•")
                            Text(line.text)
                        }
                    } else {
                        Text(line.text)
                    }
                }
                if message.more {
                    Button("More ›") { readingAll = true }
                        .font(.subheadline.weight(.semibold))
                        .buttonStyle(.plain)
                        .foregroundStyle(Palette.accent)
                        .padding(.top, 2)
                        .accessibilityIdentifier("bubble.more")
                }
            }
            .foregroundStyle(.primary)
            .textSelection(.enabled)
            .bubble(mine: false)
            if !message.documents.isEmpty {
                DocumentChips(documents: message.documents, open: open)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 5)
            }
            BubbleTime(at: message.atMs)
        }
        .messageColumn(mine: false)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("bubble.\(message.id)")
        .sheet(isPresented: $readingAll) {
            FullTextSheet(text: message.text)
        }
    }
}

/// How long ago, small and faint, under a bubble.
private struct BubbleTime: View {
    let at: Int64

    var body: some View {
        Text(ago(thenMs: at, nowMs: Store.nowMs))
            .font(.caption)
            .foregroundStyle(Palette.faint)
            .padding(.horizontal, 6)
            .padding(.top, 2)
    }
}

/// A chat bubble's look, as the prototype's .you and .bub: 15 pt text, 7 by 11 padding, 14 pt
/// corners with a 4 pt tail corner at the bottom on the writer's side. Yours in the accent tint,
/// the agent's in the neutral grey. Padding and corners grow with the text size, so a larger text
/// setting zooms the whole bubble, not only its words.
struct BubbleStyle: ViewModifier {
    let mine: Bool
    @ScaledMetric(relativeTo: .subheadline) private var padH: CGFloat = 11
    @ScaledMetric(relativeTo: .subheadline) private var padV: CGFloat = 7
    @ScaledMetric(relativeTo: .subheadline) private var radius: CGFloat = 14
    @ScaledMetric(relativeTo: .subheadline) private var tail: CGFloat = 4

    func body(content: Content) -> some View {
        content
            .font(.subheadline)
            .padding(.horizontal, padH)
            .padding(.vertical, padV)
            .background(
                UnevenRoundedRectangle(
                    topLeadingRadius: radius,
                    bottomLeadingRadius: mine ? radius : tail,
                    bottomTrailingRadius: mine ? tail : radius,
                    topTrailingRadius: radius,
                    style: .continuous
                )
                .fill(mine ? Palette.youBubble : Palette.surface)
            )
    }
}

extension View {
    /// A chat bubble: yours (`mine`) on the accent tint, the agent's on the grey.
    func bubble(mine: Bool) -> some View {
        modifier(BubbleStyle(mine: mine))
    }

    /// A message's column: at most 80% of the screen wide (85% of the feed, as the prototype's
    /// phone), on the right for yours and on the left for the agent's.
    func messageColumn(mine: Bool) -> some View {
        containerRelativeFrame(.horizontal, alignment: mine ? .trailing : .leading) { length, _ in
            length * 0.8
        }
        .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
    }
}

/// An agent's whole reply, behind "More": drawn by Inkuno's Markdown reader, with Close.
private struct FullTextSheet: View {
    let text: String
    @Environment(\.dismiss) private var dismiss
    @State private var reader = MarkdownReaderController()

    var body: some View {
        NavigationStack {
            MarkdownReaderView(controller: reader, text: text, mode: .read)
                .padding(.horizontal, 16)
                .accessibilityIdentifier("bubble.fulltext")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Close") { dismiss() }
                            .accessibilityIdentifier("bubble.close")
                    }
                    ToolbarItem(placement: .topBarLeading) {
                        Button {
                            UIPasteboard.general.string = text
                        } label: {
                            Image(systemName: "doc.on.doc")
                        }
                        .accessibilityLabel("Copy")
                    }
                }
        }
    }
}

/// A message in a task's conversation with the worker.
struct ThreadLine: View {
    let message: MessageInfo
    /// Opens a file sent with the message, from the task's channel folder.
    var open: (DocumentInfo) -> Void = { _ in }
    /// An activity line inside an unfolded "▸ Activity" run: "✓ Ran the tests", as on the Mac.
    var inFold = false

    var body: some View {
        switch message.writer {
        case .you:
            YouBubble(message: message, open: open, showsTask: false)
        case .coordinator, .worker:
            AgentBubble(message: message, open: open)
        case .activity:
            VStack(alignment: .leading, spacing: 2) {
                if !message.text.isEmpty {
                    Text(inFold ? activityLine(text: message.text) : message.text)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
                DocumentChips(documents: message.attachments, open: open)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// A file picked to go with the next message, before Send.
struct PickedFile: Identifiable, Equatable {
    let id = UUID()
    let name: String
    let data: Data

    /// The same picture types the host sends as pictures.
    var isPicture: Bool { HoomateCore.isPicture(name: name) }
}

/// The bottom box: text and Send, with an optional ＋ menu before the field and 📎 to attach
/// photos or files (10 at most, 5 MB together; the host keeps them in the channel's folder). The
/// text and the files stay when sending fails.
///
/// The keyboard: each new `focusAsk` (Reply on an item, say) puts the cursor in the field, so the
/// keyboard comes up by itself; `onFocus` tells the screen, which scrolls its feed to the end. A
/// drag down the feed hides the keyboard (`.scrollDismissesKeyboard`), and so does the button in
/// Send's place while the field is empty.
struct Composer<Leading: View>: View {
    let placeholder: String
    /// Goes up each time the field should take the cursor.
    var focusAsk: Int = 0
    /// The field took or lost the cursor.
    var onFocus: (Bool) -> Void = { _ in }
    let send: (String, [FileToSend]) -> Bool
    @ViewBuilder var leading: Leading
    @State private var text = ""
    @State private var files: [PickedFile] = []
    /// Why the last pick was not added (too many, too big, unreadable).
    @State private var notice: String?
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingPhotos = false
    @State private var choosingFiles = false
    /// Files are being dragged over the composer.
    @State private var dropping = false
    @FocusState private var focused: Bool
    /// The round buttons in the box (📎, Send, hide the keyboard); they grow with the text size.
    @ScaledMetric(relativeTo: .callout) private var control: CGFloat = 32
    @ScaledMetric(relativeTo: .footnote) private var chipHeight: CGFloat = 30

    private var canSend: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !files.isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !files.isEmpty || notice != nil {
                pickedRow
            }
            bar
        }
        // Files dragged in from another app (Files, Photos, a split-screen app) join the
        // picked files, the same as the 📎 menu's.
        .onDrop(of: [.item], isTargeted: $dropping) { providers in
            dropped(providers)
            return !providers.isEmpty
        }
        .overlay {
            if dropping {
                RoundedRectangle(cornerRadius: boxRadius, style: .continuous)
                    .strokeBorder(Palette.accent, style: StrokeStyle(lineWidth: 2, dash: [6]))
                    .allowsHitTesting(false)
            }
        }
        .photosPicker(
            isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10, matching: .images
        )
        .fileImporter(
            isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true
        ) { result in
            switch result {
            case .success(let urls): addFiles(urls)
            case .failure: notice = "Could not open those files."
            }
        }
        .onChange(of: focusAsk) { _, _ in focused = true }
        .onChange(of: focused) { _, on in onFocus(on) }
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { @MainActor in
                var picked: [PickedFile] = []
                for (i, item) in items.enumerated() {
                    // Photos come as HEIC or the like; the agent reads JPEG.
                    if let data = try? await item.loadTransferable(type: Data.self),
                       let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.8) {
                        picked.append(PickedFile(name: "Photo \(i + 1).jpg", data: jpeg))
                    }
                }
                if picked.count < items.count { notice = "Some photos could not be read." }
                add(picked)
            }
        }
    }

    /// The box's corners: round at one line, as the prototype's 21 pt box around 32 pt buttons.
    private var boxRadius: CGFloat { control / 2 + 5 }

    /// One rounded box, as the prototype's phone composer: the leading ＋ menu, 📎, the field and
    /// the round Send, with a hairline that turns accent while typing.
    private var bar: some View {
        HStack(alignment: .bottom, spacing: 4) {
            leading
            Menu {
                Button { choosingPhotos = true } label: { Label("Photos", systemImage: "photo.on.rectangle") }
                Button { choosingFiles = true } label: { Label("Files", systemImage: "folder") }
            } label: {
                Image(systemName: "paperclip")
                    .font(.system(size: control * 0.53, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: control, height: control)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Attach")
            .accessibilityIdentifier("composer.attach")
            TextField(placeholder, text: $text, axis: .vertical)
                .font(.callout)
                .lineLimit(1...5)
                .focused($focused)
                .padding(.horizontal, 2)
                .padding(.vertical, 6)
                .frame(minHeight: control)
                .accessibilityIdentifier("composer.field")
            if focused && !canSend {
                // Nothing to send yet: Send's place hides the keyboard instead.
                Button {
                    focused = false
                } label: {
                    Image(systemName: "keyboard.chevron.compact.down")
                        .font(.system(size: control * 0.5))
                        .foregroundStyle(.secondary)
                        .frame(width: control, height: control)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Hide keyboard")
                .accessibilityIdentifier("composer.hidekeyboard")
            } else {
                Button {
                    let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard canSend else { return }
                    let out = files.map { FileToSend(name: $0.name, bytes: $0.data) }
                    if send(line, out) {
                        text = ""
                        files = []
                        notice = nil
                    }
                } label: {
                    // Disabled: a grey disc with a grey arrow, not a faded accent one.
                    Image(systemName: "arrow.up")
                        .font(.system(size: control * 0.47, weight: .bold))
                        .foregroundStyle(canSend ? Palette.onAccent : Color.secondary)
                        .frame(width: control, height: control)
                        .background(Circle().fill(canSend ? Palette.accent : Color(uiColor: .tertiarySystemFill)))
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .accessibilityLabel("Send")
                .accessibilityIdentifier("composer.send")
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: boxRadius, style: .continuous).fill(Palette.bg))
        .overlay(
            RoundedRectangle(cornerRadius: boxRadius, style: .continuous)
                .strokeBorder(focused ? Palette.accent : Palette.border, lineWidth: 1))
        .animation(.easeOut(duration: 0.15), value: focused)
    }

    /// The picked files, each with ✕, and why a pick was not added.
    private var pickedRow: some View {
        VStack(alignment: .leading, spacing: 4) {
            if !files.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(files) { file in
                            HStack(spacing: 4) {
                                Image(systemName: file.isPicture ? "photo" : "paperclip")
                                    .accessibilityHidden(true)
                                Text(file.name).lineLimit(1)
                                Button {
                                    files.removeAll { $0.id == file.id }
                                } label: {
                                    Image(systemName: "xmark")
                                }
                                .accessibilityLabel("Remove \(file.name)")
                            }
                            .font(.footnote)
                            .padding(.horizontal, 9)
                            .frame(minHeight: chipHeight)
                            .background(
                                RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Palette.bg))
                            .overlay(
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .strokeBorder(Palette.border))
                        }
                    }
                }
                .accessibilityIdentifier("composer.files")
            }
            if let notice {
                Text(notice)
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .accessibilityIdentifier("composer.notice")
            }
        }
    }

    /// Adds picked files when all of them still fit; else says why and keeps the old ones.
    private func add(_ picked: [PickedFile]) {
        guard !picked.isEmpty else { return }
        let all = files + picked
        if let why = checkFiles(sizes: all.map { UInt64($0.data.count) }) {
            notice = why
            return
        }
        files = all
        notice = nil
    }

    /// Reads files from the Files app, checking the sizes before reading each.
    private func addFiles(_ urls: [URL]) {
        var picked: [PickedFile] = []
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
            let sizes = (files + picked).map { UInt64($0.data.count) } + [UInt64(max(size, 0))]
            if let why = checkFiles(sizes: sizes) {
                notice = why
                return
            }
            guard let data = try? Data(contentsOf: url) else {
                notice = "Could not read \(url.lastPathComponent)."
                return
            }
            picked.append(PickedFile(name: url.lastPathComponent, data: data))
        }
        add(picked)
    }

    /// Reads dropped files: each one's bytes in its own best type, checking the size first.
    /// The copy the system hands over is gone once its callback returns, so it is read there.
    private func dropped(_ providers: [NSItemProvider]) {
        for provider in providers {
            let types = provider.registeredTypeIdentifiers
            guard
                let type = types.first(where: { UTType($0)?.conforms(to: .data) == true })
                    ?? types.first
            else { continue }
            let suggested = provider.suggestedName
            provider.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
                var file: PickedFile?
                var why: String?
                if let url {
                    let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
                    if (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true
                        || url.hasDirectoryPath {
                        why = "Folders can't be attached."
                    } else if let reason = checkFiles(sizes: [UInt64(max(size, 0))]) {
                        why = reason
                    } else if let data = try? Data(contentsOf: url) {
                        file = droppedFile(
                            name: droppedName(suggested, url: url, type: type), data: data,
                            type: type)
                    }
                }
                let picked = file
                let reason = why
                Task { @MainActor in
                    if let picked {
                        add([picked])
                    } else {
                        notice = reason ?? "Could not read a dropped file."
                    }
                }
            }
        }
    }
}

/// A dropped file's name: the one the other app suggests, with an extension for its type.
private func droppedName(_ suggested: String?, url: URL, type: String) -> String {
    guard let suggested, !suggested.isEmpty else { return url.lastPathComponent }
    if !(suggested as NSString).pathExtension.isEmpty { return suggested }
    if let ext = UTType(type)?.preferredFilenameExtension ?? (url.pathExtension.isEmpty ? nil : url.pathExtension) {
        return "\(suggested).\(ext)"
    }
    return suggested
}

/// A dropped picture the host would not send as a picture (HEIC, say) becomes JPEG, as photos
/// picked with 📎 do; anything else goes as it is.
private func droppedFile(name: String, data: Data, type: String) -> PickedFile {
    if UTType(type)?.conforms(to: .image) == true, !HoomateCore.isPicture(name: name),
       let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.8) {
        let base = (name as NSString).deletingPathExtension
        return PickedFile(name: "\(base).jpg", data: jpeg)
    }
    return PickedFile(name: name, data: data)
}

extension Composer where Leading == EmptyView {
    init(
        placeholder: String, focusAsk: Int = 0, onFocus: @escaping (Bool) -> Void = { _ in },
        send: @escaping (String, [FileToSend]) -> Bool
    ) {
        self.init(placeholder: placeholder, focusAsk: focusAsk, onFocus: onFocus, send: send) {
            EmptyView()
        }
    }
}

/// A run of tool activity in a feed, folded under "▸ Activity · N steps"; a tap opens the lines
/// as they are.
struct ActivityFold<Line: View>: View {
    let summary: String
    let open: Bool
    let toggle: () -> Void
    @ViewBuilder let lines: Line

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(action: toggle) {
                Text("\(open ? "▾" : "▸") Activity · \(summary)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .padding(.leading, 4)
            .accessibilityIdentifier("feed.activity")
            if open {
                lines
            }
        }
    }
}
