import HoomateCore
import SwiftUI
import UIKit

/// A task: what it is, the one question it waits on with big answer buttons, its thread, and the
/// command that opens its hidden hoocode session.
struct TaskScreen: View {
    @Environment(Store.self) private var store
    let taskId: String
    @Binding var path: [Route]

    var body: some View {
        if let task = store.task(taskId) {
            content(task)
        } else {
            ContentUnavailableView("This task is gone", systemImage: "questionmark.circle")
        }
    }

    private func content(_ task: TaskInfo) -> some View {
        let thread = store.thread(taskId)
        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    HStack(spacing: 8) {
                        StatusDot(status: task.state)
                        Text(task.stateLabel)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(Palette.color(task.state))
                        Text("in \(task.channelName)")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .accessibilityIdentifier("task.state")
                    Text(task.title)
                        .font(.title2.bold())
                    if !task.summary.isEmpty {
                        Text(task.summary).foregroundStyle(.secondary)
                    }
                    if let ask = task.ask {
                        AskBox(ask: ask) { option in
                            store.answer(task: task.id, ask: ask.id, option: option)
                        }
                    }
                    if !task.steps.isEmpty {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(Array(task.steps.enumerated()), id: \.offset) { _, step in
                                Label(step.text, systemImage: step.done ? "checkmark.circle.fill" : "circle")
                                    .foregroundStyle(step.done ? .secondary : .primary)
                            }
                        }
                    }
                    if !thread.isEmpty {
                        Divider()
                        VStack(alignment: .leading, spacing: 12) {
                            ForEach(thread, id: \.id) { MessageBubble(message: $0) }
                        }
                    }
                    if let command = task.sessionCommand {
                        Divider()
                        SessionLine(title: "Session", command: command)
                            .accessibilityIdentifier("task.session")
                    }
                }
                .padding(16)
                Color.clear.frame(height: 1).id("end")
            }
            .defaultScrollAnchor(.bottom)
            .onChange(of: thread.last?.id) { _, _ in
                withAnimation { proxy.scrollTo("end", anchor: .bottom) }
            }
        }
        .navigationTitle(task.title)
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !task.closed {
                Composer(placeholder: "Reply to this task") {
                    store.reply(task: task.id, text: $0)
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarLeading) { TreeButton(path: $path) }
            ToolbarItem(placement: .topBarTrailing) { SearchButton() }
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    if task.closed {
                        Button("Reopen") { store.reopen(task.id) }
                    } else {
                        Button("Close") { store.close(task.id) }
                    }
                    if task.state == .working {
                        Button("Stop", role: .destructive) { store.stop(task.id) }
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityLabel("Task actions")
            }
        }
    }
}

/// A hoocode session's open line, with a button that copies it for the TUI.
struct SessionLine: View {
    let title: String
    let command: String
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
            HStack {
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
        }
        .onChange(of: command) { copied = false }
    }
}

/// The question a task waits on, with one full-width button per answer.
struct AskBox: View {
    let ask: AskInfo
    let answer: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(ask.question)
                .font(.headline)
            if !ask.detail.isEmpty {
                Text(ask.detail)
                    .font(.system(.footnote, design: .monospaced))
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color(.tertiarySystemBackground)))
            }
            ForEach(ask.options, id: \.id) { option in
                answerButton(option)
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 14)
                .fill(Palette.needsYou.opacity(0.10))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14).strokeBorder(Palette.needsYou.opacity(0.6), lineWidth: 1)
        )
        .accessibilityIdentifier("task.ask")
    }

    @ViewBuilder private func answerButton(_ option: AnswerButton) -> some View {
        let label = Text(option.label)
            .font(.body.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 32)
        switch option.style {
        case .primary:
            Button { answer(option.id) } label: { label }
                .buttonStyle(.borderedProminent)
        case .danger:
            Button(role: .destructive) { answer(option.id) } label: { label }
                .buttonStyle(.bordered)
        case .default:
            Button { answer(option.id) } label: { label }
                .buttonStyle(.bordered)
        }
    }
}
