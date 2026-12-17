import HoomateCore
import SwiftUI
import UIKit

/// A task, as the v2 prototype draws it: where it stands, the card for its state (the ask, the
/// stop with Resume and Restart, or the result with Close and Reopen), its progress with
/// hoocode's glyphs, and the conversation with the worker. Plain words only: the session line
/// is not shown here (⋯ › Copy session line still copies it).
struct TaskScreen: View {
    @Environment(Store.self) private var store
    let taskId: String
    @Binding var path: [Route]
    /// Activity blocks the person unfolded.
    @State private var unfolded: Set<String> = []
    @State private var renaming = false
    @State private var newTitle = ""
    /// Goes up when the field takes the cursor, so the thread scrolls to its newest line.
    @State private var typing = 0
    /// "Earlier plans" unfolded; folded by default.
    @State private var showsEarlier = false
    /// The step glyphs' column, growing with the text size.
    @ScaledMetric(relativeTo: .subheadline) private var markWidth: CGFloat = 14

    var body: some View {
        if let task = store.task(taskId) {
            content(task)
        } else {
            ContentUnavailableView("This task is gone", systemImage: "questionmark.circle")
        }
    }

    /// The header's last " · " (before the time) is non-breaking, so "agent · 2m" wraps as one piece.
    private static func keepingTimeTogether(_ rest: String) -> String {
        guard let separator = rest.range(of: " · ", options: .backwards) else { return rest }
        return rest.replacingCharacters(in: separator, with: "\u{00A0}·\u{00A0}")
    }

    private func content(_ task: TaskInfo) -> some View {
        let channel = store.channel(task.channelId)
        let place = "\(channel?.emoji ?? "") \(task.channelName)"
        let head = store.taskHead(task.id)
        let blocks = store.taskThread(taskId)
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    (Text("\(task.stateEmoji) \(head?.state ?? task.stateLabel)")
                        .foregroundColor(Palette.color(task.tone))
                        .fontWeight(.semibold)
                        + Text(Self.keepingTimeTogether(head?.rest ?? ""))
                        .foregroundColor(.secondary))
                        .font(.footnote)
                        // Two lines at most, so the time is not cut off; it wraps, never shortens.
                        .lineLimit(2)
                        .accessibilityIdentifier("task.state")
                    if let back = head?.back {
                        Text(back)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(
                                RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.panel))
                            .padding(.top, -4)
                    }
                    // No summary line here, as on the Mac: it holds the worker's newest words, which
                    // Final answer keeps back until the turn ends. The Done card shows the result.
                    stateCard(task)
                    if !task.steps.isEmpty {
                        progress(task)
                    }
                    if let earlier = task.earlierPlans, !task.pastPlans.isEmpty {
                        earlierPlans(earlier, task.pastPlans)
                            .padding(.top, task.steps.isEmpty ? 0 : -6)
                    }
                    if !blocks.isEmpty {
                        conversation(blocks, of: task)
                            .padding(.top, 6)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 6)
                .padding(.bottom, 16)
                Color.clear.frame(height: 1).id("end")
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: blocks.last?.messages.last?.id) { _, _ in
                withAnimation { proxy.scrollTo("end", anchor: .bottom) }
            }
            .onChange(of: typing) { _, _ in
                withAnimation { proxy.scrollTo("end", anchor: .bottom) }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Goes to this task's agent")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .accessibilityIdentifier("task.replyhint")
                Composer(placeholder: placeholder(task), onFocus: { if $0 { typing += 1 } }) {
                    store.reply(task: task.id, text: $0, files: $1)
                }
            }
            .padding(.horizontal, 10)
            .padding(.top, 6)
            .padding(.bottom, 6)
            .background(Palette.bg)
        }
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(task.title).font(.headline).lineLimit(1)
                    Text(place).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            ToolbarItem(placement: .topBarTrailing) { menu(task) }
        }
        .alert("Rename task", isPresented: $renaming) {
            TextField("Name", text: $newTitle)
            Button("Save") { store.rename(row: "task:\(task.id)", to: newTitle) }
            Button("Cancel", role: .cancel) {}
        }
    }

    /// The card for the task's state, from the shared words, as on the Mac.
    @ViewBuilder private func stateCard(_ task: TaskInfo) -> some View {
        switch task.card?.kind {
        case .ask:
            if let ask = task.ask, let card = task.card {
                Card(title: card.title, color: Palette.amberText, fill: Palette.amberSoft) {
                    AskBlock(ask: ask) { store.answer(task: task.id, ask: ask.id, option: $0) }
                }
            }
        case .stop:
            Card(title: task.card?.title ?? "", color: Palette.stopped) {
                Text(task.card?.reason ?? "")
                HStack {
                    Button("Resume") { store.resume(task.id) }
                        .buttonStyle(.borderedProminent)
                    Button("Restart in a new session") { store.restart(task.id) }
                        .buttonStyle(.bordered)
                }
            }
            .accessibilityIdentifier("task.stopped")
        case .done:
            Card(title: task.card?.title ?? "", color: Palette.done) {
                if !task.result.isEmpty {
                    Text(task.result).textSelection(.enabled)
                }
                if !task.documents.isEmpty {
                    DocumentChips(documents: task.documents) { open($0, of: task) }
                }
                if task.closed {
                    Button("Reopen") { store.reopen(task.id) }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("task.reopen")
                } else {
                    Button("Close task") { store.close(task.id) }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("task.close")
                }
            }
        case nil:
            EmptyView()
        }
        if task.documentsSoFar {
            if !task.documents.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    SectionHead(text: "Documents so far")
                    DocumentChips(documents: task.documents) { open($0, of: task) }
                }
            }
        }
    }

    /// Opens a result file in the viewer; it lives in the task's channel folder.
    private func open(_ document: DocumentInfo, of task: TaskInfo) {
        path.append(.document(channel: task.channelId, path: document.path))
    }

    private func progress(_ task: TaskInfo) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionHead(text: task.progress)
                .padding(.bottom, 6)
            ForEach(Array(task.steps.enumerated()), id: \.offset) { _, step in
                stepRow(step)
                    .padding(.vertical, 3)
            }
        }
        .accessibilityIdentifier("task.progress")
    }

    /// A step as the prototype's: the glyph bold in its colour in a narrow column, the words in
    /// the body colour, grey only while still to do.
    private func stepRow(_ step: StepInfo, small: Bool = false) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(step.mark)
                .fontWeight(.bold)
                .foregroundStyle(markColor(step.mark))
                .frame(minWidth: markWidth)
            Text(step.text)
                .foregroundStyle(step.mark == "○" ? Color.secondary : Color.primary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(small ? Font.caption : Font.subheadline)
    }

    /// The agent's earlier to-do lists under "▸ Earlier plans · 2", folded until tapped: a small
    /// grey line, as the prototype's; each plan under a hairline on its left.
    private func earlierPlans(_ title: String, _ plans: [PastPlanInfo]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.easeOut(duration: 0.15)) { showsEarlier.toggle() }
            } label: {
                Text("\(showsEarlier ? "▾" : "▸") \(title)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if showsEarlier {
                ForEach(Array(plans.enumerated()), id: \.offset) { _, plan in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(plan.done)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        ForEach(Array(plan.steps.enumerated()), id: \.offset) { _, step in
                            stepRow(step, small: true)
                        }
                    }
                    .padding(.leading, 10)
                    .overlay(alignment: .leading) {
                        Rectangle().fill(Palette.border).frame(width: 1)
                    }
                    .padding(.leading, 4)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityIdentifier("task.earlierplans")
    }

    private func markColor(_ mark: String) -> Color {
        switch mark {
        case "✓": Palette.done
        case "◉": Palette.accent
        case "⊗": Palette.stopped
        default: Palette.faint
        }
    }

    private func conversation(_ blocks: [ThreadBlock], of task: TaskInfo) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHead(text: "Conversation with the worker")
            ForEach(blocks, id: \.id) { block in
                if block.activity {
                    let open = unfolded.contains(block.id)
                    Button {
                        if open { _ = unfolded.remove(block.id) } else { _ = unfolded.insert(block.id) }
                    } label: {
                        Text("\(open ? "▾" : "▸") Activity · \(block.summary)")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    if open {
                        ForEach(block.messages, id: \.id) { ThreadLine(message: $0, inFold: true) }
                    }
                } else {
                    ForEach(block.messages, id: \.id) { m in
                        ThreadLine(message: m) { self.open($0, of: task) }
                    }
                }
            }
        }
    }

    /// The task's menu from the shared rules: Rename, Stop, Restart, Copy session line, Close
    /// or Reopen, as on the Mac.
    private func menu(_ task: TaskInfo) -> some View {
        Menu {
            RowMenuItems(key: "task:\(task.id)") { entry in
                switch entry.action {
                case .rename:
                    newTitle = task.title
                    renaming = true
                case .copySession:
                    if let command = task.sessionCommand { UIPasteboard.general.string = command }
                default: break
                }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel("Task actions")
        .accessibilityIdentifier("task.menu")
    }

    /// The composer's hint from the shared words, as on the Mac.
    private func placeholder(_ task: TaskInfo) -> String { task.replyHint }
}

/// A card on the task view, as the prototype's .tcard: a small bold coloured title line, then its
/// content, on the panel grey (an ask on soft amber), 10 pt corners, no outline. Padding and
/// corners grow with the text size.
private struct Card<Content: View>: View {
    let title: String
    let color: Color
    var fill: Color = Palette.panel
    @ViewBuilder let content: Content
    @ScaledMetric(relativeTo: .subheadline) private var padH: CGFloat = 12
    @ScaledMetric(relativeTo: .subheadline) private var padV: CGFloat = 10
    @ScaledMetric(relativeTo: .subheadline) private var radius: CGFloat = 10

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.caption.weight(.bold)).foregroundStyle(color)
            content
        }
        .font(.subheadline)
        .padding(.horizontal, padH)
        .padding(.vertical, padV)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(fill))
    }
}

/// A section's small grey capitals: "PROGRESS · 2 OF 4", "CONVERSATION WITH THE WORKER".
private struct SectionHead: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .tracking(0.5)
            .textCase(.uppercase)
            .foregroundStyle(.secondary)
    }
}
