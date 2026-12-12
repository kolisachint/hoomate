import HoomateCore
import SwiftUI

/// A channel: its feed, where you ask. The tasks open from the right-panel button, as Inkuno's
/// panel does; the left button goes back to the tree from anywhere.
struct ChannelScreen: View {
    @Environment(Store.self) private var store
    let channelId: String
    @Binding var path: [Route]
    @State private var showTasks = false
    /// The task picked in the sheet, pushed once the sheet has gone: a push while it is still
    /// closing can be dropped.
    @State private var picked: String?

    var body: some View {
        let channel = store.channel(channelId)
        let tasks = store.tasks(in: channelId)
        feed(tasks: tasks)
            .navigationTitle(channel?.name ?? "Channel")
            .navigationBarTitleDisplayMode(.inline)
            .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) { TreeButton(path: $path) }
                ToolbarItem(placement: .topBarTrailing) { SearchButton() }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { showTasks = true } label: {
                        Image(systemName: "sidebar.trailing")
                            .overlay(alignment: .topTrailing) {
                                let waiting = tasks.filter { $0.state == .needsYou }.count
                                if waiting > 0 {
                                    Text("\(waiting)")
                                        .font(.caption2.bold())
                                        .foregroundStyle(.white)
                                        .padding(.horizontal, 4)
                                        .background(Capsule().fill(Palette.needsYou))
                                        .offset(x: 8, y: -8)
                                }
                            }
                    }
                    .accessibilityLabel(tasks.isEmpty ? "Tasks" : "Tasks (\(tasks.count))")
                    .accessibilityIdentifier("channel.tasks")
                }
            }
            .sheet(isPresented: $showTasks, onDismiss: pushPicked) {
                NavigationStack {
                    TaskList(tasks: tasks, session: channel?.sessionCommand) { id in
                        picked = id
                        showTasks = false
                    }
                    .navigationTitle(tasks.isEmpty ? "Tasks" : "Tasks (\(tasks.count))")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { showTasks = false }
                        }
                    }
                }
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .accessibilityIdentifier("tasks.sheet")
            }
    }

    private func pushPicked() {
        if let id = picked {
            picked = nil
            path.append(.task(id))
        }
    }

    private func feed(tasks: [TaskInfo]) -> some View {
        let messages = store.feed(channelId)
        let byId = Dictionary(tasks.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    if messages.isEmpty {
                        Text("Ask anything here. Small things get an answer here; bigger work becomes a task. Start with /task to make one at once, or send /new for a fresh chat.")
                            .foregroundStyle(.secondary)
                            .padding(.top, 24)
                    }
                    ForEach(messages, id: \.id) { message in
                        VStack(alignment: .leading, spacing: 8) {
                            MessageBubble(message: message)
                            if message.card, let id = message.taskId, let task = byId[id] {
                                TaskCard(task: task) { path.append(.task(id)) }
                            }
                        }
                        .id(message.id)
                    }
                }
                .padding(16)
            }
            .defaultScrollAnchor(.bottom)
            .onChange(of: messages.last?.id) { _, last in
                if let last { withAnimation { proxy.scrollTo(last, anchor: .bottom) } }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Composer(placeholder: "Ask, or /task to start one") {
                store.ask(channel: channelId, text: $0)
            }
        }
    }
}

/// A task under the message about it: its state, and its question when it waits on you.
struct TaskCard: View {
    let task: TaskInfo
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    StatusDot(status: task.state)
                    Text(task.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .multilineTextAlignment(.leading)
                    Spacer()
                    Text(task.stateLabel)
                        .font(.caption)
                        .foregroundStyle(Palette.color(task.state))
                }
                if let ask = task.ask, task.state == .needsYou {
                    Text(ask.question)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.leading)
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(
                        task.state == .needsYou ? Palette.needsYou : Color(.separator), lineWidth: 1)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("card.\(task.id)")
    }
}

/// The channel's tasks: the open ones first, newest first. Under them, the channel's own
/// session, once its coordinator has one.
struct TaskList: View {
    let tasks: [TaskInfo]
    var session: String? = nil
    let open: (String) -> Void

    var body: some View {
        List {
            if tasks.isEmpty {
                Text("No tasks yet.").foregroundStyle(.secondary)
            }
            ForEach(tasks, id: \.id) { task in
                Button { open(task.id) } label: {
                    HStack(spacing: 10) {
                        StatusDot(status: task.state)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(task.title).foregroundStyle(.primary)
                            Text(task.stateLabel)
                                .font(.caption)
                                .foregroundStyle(Palette.color(task.state))
                        }
                        Spacer()
                        Text(ago(thenMs: task.updatedAtMs, nowMs: Int64(Date().timeIntervalSince1970 * 1000)))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .frame(minHeight: 44)
                }
            }
            if let session {
                SessionLine(title: "Channel session", command: session)
                    .padding(.vertical, 4)
                    .accessibilityIdentifier("channel.session")
            }
        }
        .listStyle(.plain)
    }
}
