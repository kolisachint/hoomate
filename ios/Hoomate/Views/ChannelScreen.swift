import HoomateCore
import SwiftUI

/// A channel, as the v2 prototype draws it: the agent's feed with items that carry their own
/// buttons, the Active tray, and the composer with its "Who decides" menu and Reply.
struct ChannelScreen: View {
    @Environment(Store.self) private var store
    let channelId: String
    @Binding var path: [Route]
    @State private var mode: ComposeMode = .auto
    /// The task the next message goes to (↩ Reply on an item, or a tray chip's Reply).
    @State private var replyTo: String?
    /// Goes up when the field takes the cursor, so the feed scrolls to its newest line.
    @State private var typing = 0
    /// Goes up at each Reply, so the field takes the cursor, also on the same item again.
    @State private var focusAsk = 0
    /// Activity blocks the person unfolded.
    @State private var unfolded: Set<String> = []

    var body: some View {
        let channel = store.channel(channelId)
        let blocks = store.feedBlocks(channelId)
        let morning = channel?.home == true ? store.morningLine : nil
        let actions = FeedActions(
            openTask: { path.append(.task($0)) },
            replyTo: {
                replyTo = $0
                focusAsk += 1
            },
            openDocument: { path.append(.document(channel: $0, path: $1.path)) })
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if let morning {
                        Text(morning)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("home.morning")
                    }
                    if blocks.isEmpty {
                        Text(
                            "Ask anything here. The channel agent answers small things itself and starts a task for bigger work."
                        )
                        .foregroundStyle(.secondary)
                        .padding(.top, 24)
                    }
                    ForEach(blocks, id: \.id) { block in
                        if block.activity {
                            let open = unfolded.contains(block.id)
                            ActivityFold(summary: block.summary, open: open) {
                                if open { _ = unfolded.remove(block.id) } else { _ = unfolded.insert(block.id) }
                            } lines: {
                                ForEach(block.entries, id: \.message.id) { row($0, actions) }
                            }
                        } else {
                            ForEach(block.entries, id: \.message.id) { row($0, actions) }
                        }
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(16)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: blocks.last?.entries.last?.message.id) { _, last in
                if last != nil { withAnimation { proxy.scrollTo("end", anchor: .bottom) } }
            }
            .onChange(of: typing) { _, _ in
                withAnimation { proxy.scrollTo("end", anchor: .bottom) }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { ConnectionBanner() }
        .safeAreaInset(edge: .bottom, spacing: 0) { bottom(channel) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text("\(channel?.emoji ?? "") \(channel?.name ?? "Channel")")
                        .font(.headline)
                        .lineLimit(1)
                    if let about = channel?.description, !about.isEmpty {
                        Text(about).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                .accessibilityIdentifier("channel.title")
            }
            if let channel, !channel.home {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { path.append(.channelSettings(channel.id)) } label: {
                        Image(systemName: "info.circle")
                    }
                    .accessibilityLabel("Channel settings")
                    .accessibilityIdentifier("channel.settings")
                }
            }
        }
    }

    /// One feed entry; in Home, entries from other channels say where they came from.
    private func row(_ entry: FeedEntry, _ actions: FeedActions) -> some View {
        FeedRow(
            channelId: entry.channelId, channelName: entry.channelName,
            channelEmoji: entry.channelEmoji, message: entry.message,
            showChannel: entry.channelId != channelId, actions: actions
        )
        .id(entry.message.id)
    }

    @ViewBuilder private func bottom(_ channel: ChannelInfo?) -> some View {
        let active = store.active(channelId)
        let target = replyTo.flatMap { store.task($0) }
        VStack(alignment: .leading, spacing: 8) {
            if !active.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        Text("Active").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                        ForEach(active, id: \.id) { task in
                            Button { path.append(.task(task.id)) } label: {
                                Text("\(task.stateEmoji) \(task.title)")
                                    .font(.footnote)
                                    .lineLimit(1)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(Capsule().strokeBorder(Color(.separator)))
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("tray.\(task.id)")
                        }
                    }
                }
                .accessibilityIdentifier("channel.tray")
            }
            if let target {
                HStack(spacing: 6) {
                    Text("↩ Replying to \(target.stateEmoji)")
                    Text(target.title).bold().lineLimit(1)
                    Spacer()
                    Button { replyTo = nil } label: { Image(systemName: "xmark") }
                        .accessibilityLabel("Cancel reply")
                }
                .font(.footnote)
                .accessibilityIdentifier("composer.replyto")
            } else if mode != .auto {
                Text(mode.label)
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(Palette.accent)
                    .accessibilityIdentifier("composer.mode")
            }
            Composer(
                placeholder: target != nil ? "Reply to the task" : "Message \(channel?.name ?? "")",
                // Reply on an item brings the keyboard up for it.
                focusAsk: focusAsk,
                onFocus: { if $0 { typing += 1 } }
            ) { text, files in
                let sent = store.say(
                    channel: channelId, text: text, mode: mode, task: replyTo, files: files)
                if sent {
                    mode = .auto
                    replyTo = nil
                }
                return sent
            } leading: {
                Menu {
                    Section("Who decides") {
                        ForEach([ComposeMode.auto, .answer, .task], id: \.self) { m in
                            Button {
                                mode = m
                            } label: {
                                if m == mode { Label(m.label, systemImage: "checkmark") } else { Text(m.label) }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "plus.circle")
                        .font(.system(size: 26))
                        .frame(minWidth: 44, minHeight: 44)
                }
                .disabled(target != nil)
                .accessibilityLabel("More")
                .accessibilityIdentifier("composer.plus")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
    }
}

extension ComposeMode {
    /// The words of the composer's "Who decides" menu.
    var label: String {
        switch self {
        case .auto: "Let the agent decide"
        case .answer: "Just answer"
        case .task: "Start a task"
        }
    }
}
