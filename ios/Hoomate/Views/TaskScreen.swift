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

    var body: some View {
        if let task = store.task(taskId) {
            content(task)
        } else {
            ContentUnavailableView("This task is gone", systemImage: "questionmark.circle")
        }
    }

    private func content(_ task: TaskInfo) -> some View {
        let channel = store.channel(task.channelId)
        let place = "\(channel?.emoji ?? "") \(task.channelName)"
        let head = store.taskHead(task.id)
        let blocks = store.taskThread(taskId)
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    (Text("\(task.stateEmoji) \(head?.state ?? task.stateLabel)")
                        .foregroundColor(Palette.color(task.tone))
                        .fontWeight(.medium)
                        + Text(head?.rest ?? "")
                        .foregroundColor(.secondary))
                        .font(.subheadline)
                        .accessibilityIdentifier("task.state")
                    if let back = head?.back {
                        Text(back)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemBackground)))
                    }
                    // No summary line here, as on the Mac: it holds the worker's newest words, which
                    // Final answer keeps back until the turn ends. The Done card shows the result.
                    stateCard(task)
                    if !task.steps.isEmpty {
                        progress(task)
                    }
                    if let earlier = task.earlierPlans, !task.pastPlans.isEmpty {
                        earlierPlans(earlier, task.pastPlans)
                    }
                    if !blocks.isEmpty {
                        conversation(blocks, of: task)
                    }
                }
                .padding(16)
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
                Composer(placeholder: placeholder(task), onFocus: { if $0 { typing += 1 } }) {
                    store.reply(task: task.id, text: $0, files: $1)
                }
                Text("Goes to this task's agent")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("task.replyhint")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(.bar)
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
                Card(title: card.title, color: Palette.needsYou) {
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
                    Button("✅ Close task") { store.close(task.id) }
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
                    Text("Documents so far")
                        .font(.caption.weight(.semibold))
                        .textCase(.uppercase)
                        .foregroundStyle(.secondary)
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
        VStack(alignment: .leading, spacing: 6) {
            Text(task.progress)
                .font(.caption.weight(.semibold))
                .textCase(.uppercase)
                .foregroundStyle(.secondary)
            ForEach(Array(task.steps.enumerated()), id: \.offset) { _, step in
                stepRow(step)
            }
        }
        .accessibilityIdentifier("task.progress")
    }

    private func stepRow(_ step: StepInfo) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(step.mark)
                .font(.body.monospaced())
                .foregroundStyle(markColor(step.mark))
            Text(step.text)
                .foregroundStyle(step.done ? .secondary : .primary)
        }
    }

    /// The agent's earlier to-do lists under "Earlier plans · 2", folded until tapped.
    private func earlierPlans(_ title: String, _ plans: [PastPlanInfo]) -> some View {
        DisclosureGroup(isExpanded: $showsEarlier) {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(Array(plans.enumerated()), id: \.offset) { _, plan in
                    VStack(alignment: .leading, spacing: 6) {
                        Text(plan.done)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        ForEach(Array(plan.steps.enumerated()), id: \.offset) { _, step in
                            stepRow(step)
                        }
                    }
                }
            }
            .padding(.top, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
        } label: {
            Text(title)
                .font(.caption.weight(.semibold))
                .textCase(.uppercase)
                .foregroundStyle(.secondary)
        }
        .tint(.secondary)
        .accessibilityIdentifier("task.earlierplans")
    }

    private func markColor(_ mark: String) -> Color {
        switch mark {
        case "✓": Palette.done
        case "◉": Palette.working
        case "⊗": Palette.stopped
        default: .secondary
        }
    }

    private func conversation(_ blocks: [ThreadBlock], of task: TaskInfo) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Conversation with the worker")
                .font(.caption.weight(.semibold))
                .textCase(.uppercase)
                .foregroundStyle(.secondary)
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

/// A card on the task view: a coloured title line, then its content.
private struct Card<Content: View>: View {
    let title: String
    let color: Color
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(color)
            content
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 14).fill(color.opacity(0.08)))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(color.opacity(0.5)))
    }
}
