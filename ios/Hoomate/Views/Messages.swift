import HoomateCore
import SwiftUI
import UIKit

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
    let message: MessageInfo
    /// In Home, rows from other channels say where they came from.
    var showChannel = false
    let actions: FeedActions

    var body: some View {
        if let item = message.item {
            AgentBlock(
                emoji: channelEmoji, name: channelName, at: message.atMs,
                place: showChannel ? channelName : nil, event: eventHead(item),
                openTask: actions.openTask
            ) {
                ItemBody(channelId: channelId, message: message, item: item, actions: actions)
            }
            .accessibilityIdentifier("item.\(message.id)")
        } else {
            switch message.writer {
            case .activity:
                Text(message.text)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, 44)
            case .you:
                YouBubble(message: message)
            case .coordinator, .worker:
                AgentBlock(
                    emoji: channelEmoji, name: channelName, at: message.atMs,
                    place: showChannel ? channelName : nil, event: nil,
                    openTask: actions.openTask
                ) {
                    Text(message.text).textSelection(.enabled)
                    if let id = message.taskId, let task = store.task(id) {
                        TaskLink(task: task) { actions.openTask(id) }
                    }
                }
            }
        }
    }

    private func eventHead(_ item: ItemInfo) -> EventHead? {
        guard let id = message.taskId else {
            return item.kind == .ask ? EventHead(word: "🙋 Needs you", task: nil) : nil
        }
        let word =
            switch item.kind {
            case .ask: "🙋 Needs you"
            case .result: "✅ Done"
            case .stop: "⏸️ Stopped"
            }
        return EventHead(word: word, task: store.task(id))
    }
}

struct EventHead {
    let word: String
    let task: TaskInfo?
}

/// The channel agent's avatar and header ("Garden agent · 🙋 Needs you · Task"), then its content.
struct AgentBlock<Content: View>: View {
    let emoji: String
    let name: String
    let at: Int64
    var place: String?
    var event: EventHead?
    var openTask: (String) -> Void = { _ in }
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Text(emoji)
                .font(.body)
                .frame(width: 32, height: 32)
                .background(Circle().fill(Color(.secondarySystemBackground)))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 6) {
                header
                content
            }
            Spacer(minLength: 0)
        }
    }

    private var header: some View {
        HStack(spacing: 4) {
            Text("\(name) agent").font(.subheadline.weight(.semibold))
            if let place, event == nil {
                Text("in \(place)").font(.caption).foregroundStyle(.secondary)
            }
            if let event {
                Text("· \(event.word)").font(.caption).foregroundStyle(.secondary)
                if let task = event.task {
                    Text("·").font(.caption).foregroundStyle(.secondary)
                    Button(task.title) { openTask(task.id) }
                        .font(.caption.weight(.medium))
                        .lineLimit(1)
                        .buttonStyle(.plain)
                        .foregroundStyle(Palette.accent)
                }
            }
            Spacer(minLength: 4)
            Text(ago(thenMs: at, nowMs: Store.nowMs))
                .font(.caption)
                .foregroundStyle(.tertiary)
        }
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

    var body: some View {
        let task = message.taskId.flatMap { store.task($0) }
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
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(item.kind == .ask && item.live ? Palette.needsYou.opacity(0.08) : Color(.secondarySystemBackground))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(item.kind == .ask && item.live ? Palette.needsYou.opacity(0.6) : .clear)
        )
        if let settled = item.settled {
            Text(settled)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("item.settled")
        }
        if let id = message.taskId {
            HStack(spacing: 16) {
                if task?.closed != true {
                    Button("↩ Reply") { actions.replyTo(id) }
                }
                Button("Details ›") { actions.openTask(id) }
            }
            .font(.footnote.weight(.medium))
            .buttonStyle(.plain)
            .foregroundStyle(Palette.accent)
        }
    }
}

/// An ask: 🔐 an approval with its full-width buttons, or ❓ a question with numbered options,
/// the suggested one marked. Without `live` only the question shows.
struct AskBlock: View {
    let ask: AskInfo
    var live = true
    let answer: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("\(ask.approval ? "🔐" : "❓") \(ask.question)")
                .font(.headline)
            if !ask.detail.isEmpty {
                Text(ask.detail)
                    .font(.system(.footnote, design: .monospaced))
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color(.tertiarySystemBackground)))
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
            .font(.body.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 32)
        switch option.style {
        case .primary:
            Button { answer(option.id) } label: { label }.buttonStyle(.borderedProminent)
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
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .frame(width: 22, height: 22)
                    .background(RoundedRectangle(cornerRadius: 5).strokeBorder(Color(.separator)))
                Text(option.label)
                    .font(.body.weight(.semibold))
                    .multilineTextAlignment(.leading)
                Spacer()
                if option.style == .primary {
                    Text("Suggested")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(Palette.accent.opacity(0.15)))
                        .foregroundStyle(Palette.accent)
                }
            }
            .padding(10)
            .frame(maxWidth: .infinity, minHeight: 44)
            .background(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(.separator)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(option.style == .primary ? "\(option.label), suggested" : option.label)
    }
}

/// A result's files, one chip each (📄 and the title); a tap opens it in the viewer.
struct DocumentChips: View {
    let documents: [DocumentInfo]
    let open: (DocumentInfo) -> Void

    var body: some View {
        if !documents.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(documents, id: \.path) { doc in
                        Button { open(doc) } label: {
                            Text("📄 \(doc.title)")
                                .font(.footnote)
                                .lineLimit(1)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(Capsule().strokeBorder(Color(.separator)))
                                .contentShape(Capsule())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("document.chip.\(doc.path)")
                    }
                }
            }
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
            HStack(spacing: 6) {
                Text(task.stateEmoji)
                Text(task.title).lineLimit(1)
                Spacer()
                Text(task.stateLabel).font(.caption).foregroundStyle(Palette.color(task.state))
            }
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(.separator)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("card.\(task.id)")
    }
}

/// The person's message, on the right; "↳ to 🔄 Task" when it went to a task.
private struct YouBubble: View {
    @Environment(Store.self) private var store
    let message: MessageInfo

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            HStack {
                Spacer(minLength: 48)
                Text(message.text)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(RoundedRectangle(cornerRadius: 18).fill(Palette.accent))
            }
            if let id = message.taskId, let task = store.task(id) {
                Text("↳ to \(task.stateEmoji) \(task.title)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
    }
}

/// A message in a task's conversation with the worker.
struct ThreadLine: View {
    let message: MessageInfo

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(message.writer == .you ? "You" : message.writer == .activity ? "" : "Worker")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .frame(width: 52, alignment: .leading)
            Text(message.text)
                .font(message.writer == .activity ? .footnote : .body)
                .foregroundStyle(message.writer == .activity ? .secondary : .primary)
                .textSelection(.enabled)
            Spacer(minLength: 0)
        }
    }
}

/// The bottom box: text and Send, with an optional ＋ menu before the field. The text stays when
/// sending fails.
struct Composer<Leading: View>: View {
    let placeholder: String
    let send: (String) -> Bool
    @ViewBuilder var leading: Leading
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            leading
            TextField(placeholder, text: $text, axis: .vertical)
                .lineLimit(1...5)
                .focused($focused)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(RoundedRectangle(cornerRadius: 20).fill(Color(.secondarySystemBackground)))
                .accessibilityIdentifier("composer.field")
            Button {
                let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
                if !line.isEmpty, send(line) { text = "" }
            } label: {
                Image(systemName: "arrow.up.circle.fill")
                    .font(.system(size: 32))
            }
            .frame(minWidth: 44, minHeight: 44)
            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("composer.send")
        }
    }
}

extension Composer where Leading == EmptyView {
    init(placeholder: String, send: @escaping (String) -> Bool) {
        self.init(placeholder: placeholder, send: send) { EmptyView() }
    }
}

/// A hoocode session's open line, with a button that copies it for the TUI.
struct SessionLine: View {
    let title: String
    let command: String
    @State private var copied = false

    var body: some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
            Text(command)
                .font(.system(.footnote, design: .monospaced))
                .lineLimit(2)
                .textSelection(.enabled)
            Spacer()
            Button(copied ? "Copied" : "Copy") {
                UIPasteboard.general.string = command
                copied = true
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .onChange(of: command) { copied = false }
    }
}
