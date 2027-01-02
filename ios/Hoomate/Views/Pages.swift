import AVKit
import HoomateCore
import InkunoMarkdown
import SwiftUI

// A task, an artefact, and a context: each fills the screen.

// MARK: A task

struct TaskView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let taskId: String
    @State private var showSteps = false
    @State private var showActivity = false

    var body: some View {
        if let task = store.task(taskId) {
            PageScroll {
                PageHead(title: task.title, small: true)
                state(task)
                OfflineLine()
                now(task).padding(.top, 6)
                if !task.artefacts.isEmpty {
                    CardList(items: task.artefacts) { ArtefactLine(row: $0) }
                }
                if !task.steps.isEmpty || !task.earlier.isEmpty { steps(task) }
                if !task.decisions.isEmpty {
                    PartHead(title: "Decisions")
                    ForEach(Array(task.decisions.enumerated()), id: \.offset) { _, item in
                        DecisionLine(decision: item)
                    }
                }
                if !task.messages.isEmpty {
                    PartHead(title: "Messages")
                    ForEach(task.messages, id: \.id) { FeedRow(channelId: task.channelId, line: $0) }
                }
            }
            .framed(.task(taskId)) { MessageBox(to: .task(taskId), hint: task.hint) }
            .channelLinks(task.channelId, store: store, nav: nav)
        } else {
            PageScroll {
                PageHead(title: "Task")
                QuietLine("This task is gone.")
            }
            .framed(.task(taskId))
        }
    }

    private func state(_ task: TaskPage) -> some View {
        HStack(spacing: 6) {
            MarkView(mark: task.mark)
            Text(task.word)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(color(task.mark))
                .accessibilityIdentifier("task.state")
            if !task.schedule.isEmpty {
                WordButton("· \(task.schedule)", id: "task.schedule") {
                    if let form = store.read(nil, { $0.scheduleEdit(scheduleId: task.scheduleId) }) {
                        nav.show(.schedule(form, fromBox: nil))
                    }
                }
            }
        }
    }

    private func color(_ mark: StateMark) -> Color {
        switch mark {
        case .needsYou, .stuck: Palette.amber
        case .stopped: Palette.red
        case .working, .inLine: Palette.accent
        default: Palette.muted
        }
    }

    /// What matters now: the question, the stop, the result, or the step it is on.
    @ViewBuilder private func now(_ task: TaskPage) -> some View {
        if let turn = task.turn {
            TurnBlock(turn: turn)
                .padding(14)
                .cardBack(edge: turn.stopped ? Palette.border : Palette.amberLine.opacity(0.55))
        } else if task.dropped {
            VStack(alignment: .leading, spacing: 10) {
                Text("You dropped this.").font(.headline)
                Button("Pick it up again") { act(.resume) }.buttonStyle(WideButton(look: .main))
            }
            .padding(14)
            .cardBack()
        } else if task.mark == .working || task.mark == .stuck || task.mark == .inLine {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 11) {
                    if task.mark == .inLine {
                        Image(systemName: "clock").foregroundStyle(Palette.faint)
                    } else {
                        ProgressRing(part: task.progress.part, color: Palette.color(task.live?.alive ?? .working))
                    }
                    Text(task.line).font(.callout.weight(.semibold))
                    Spacer(minLength: 6)
                    Button("Stop") { act(.stop) }
                        .buttonStyle(WideButton(look: .danger, wide: false))
                        .accessibilityIdentifier("task.stop")
                }
                if let live = task.live { alive(live) }
                if !task.activity.isEmpty {
                    if showActivity {
                        ForEach(Array(task.activity.enumerated()), id: \.offset) { _, line in
                            Text(line).font(.footnote).foregroundStyle(Palette.muted)
                        }
                    }
                    WordButton(showActivity ? "Hide activity" : "Show activity", id: "task.activity") {
                        showActivity.toggle()
                    }
                }
            }
            .padding(14)
            .cardBack()
        } else {
            RichText(text: task.line).font(.callout).accessibilityIdentifier("task.result")
        }
    }

    /// How its agent is, how long it runs, and what helps with one that says nothing.
    @ViewBuilder private func alive(_ live: Live) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            // Empty when the line above says what it does.
            if !live.words.isEmpty {
                Text(live.words)
                    .foregroundStyle(live.alive == .stuck ? Palette.amber : Palette.muted)
                    .accessibilityIdentifier("task.live")
            }
            if !live.time.isEmpty {
                Text(live.time).foregroundStyle(Palette.faint)
            }
        }
        .font(.footnote)
        if live.ask {
            HStack(spacing: 8) {
                Button("Check") { act(.check) }
                    .buttonStyle(WideButton(wide: false))
                    .accessibilityIdentifier("task.check")
                Button("Retry this step") { act(.resume) }
                    .buttonStyle(WideButton(wide: false))
                    .accessibilityIdentifier("task.retry")
            }
        }
    }

    private func act(_ action: MenuAction) {
        store.tell { try $0.act(node: .task(taskId), action: action) }
    }

    private func steps(_ task: TaskPage) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Button { withAnimation(.easeOut(duration: 0.18)) { showSteps.toggle() } } label: {
                HStack(spacing: 9) {
                    Text("Steps").font(.subheadline.weight(.semibold)).foregroundStyle(Palette.muted)
                    ProgressView(value: min(1, max(0, task.progress.part)))
                        .tint(Palette.accent)
                        .frame(width: 90)
                    Text("\(task.progress.done) of \(task.progress.total)")
                        .font(.footnote)
                        .foregroundStyle(Palette.faint)
                    Spacer(minLength: 4)
                    Text(showSteps ? "Hide" : "Show").font(.subheadline.weight(.medium)).foregroundStyle(Palette.accent)
                }
                .frame(minHeight: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("task.steps")
            if showSteps {
                rows(task.steps)
                ForEach(Array(task.earlier.enumerated()), id: \.offset) { index, plan in
                    Text(task.earlier.count == 1 ? "Earlier plan" : "Earlier plan \(index + 1)")
                        .font(.footnote)
                        .foregroundStyle(Palette.faint)
                        .padding(.top, 6)
                    rows(plan).opacity(0.75)
                }
            }
        }
        .padding(.top, 14)
    }

    private func rows(_ steps: [StepRow]) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Image(systemName: icon(step.mark))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(tint(step.mark))
                        .frame(width: 16)
                        .accessibilityHidden(true)
                    Text(step.text)
                        .font(.subheadline)
                        .foregroundStyle(step.mark == .toDo ? Palette.muted : Palette.text)
                }
            }
        }
    }

    private func icon(_ mark: StepMark) -> String {
        switch mark {
        case .done: "checkmark"
        case .doing: "circle.inset.filled"
        case .toDo: "circle"
        case .stopped: "xmark"
        }
    }

    private func tint(_ mark: StepMark) -> Color {
        switch mark {
        case .done: Palette.green
        case .doing: Palette.accent
        case .toDo: Palette.faint
        case .stopped: Palette.red
        }
    }
}

// MARK: An artefact

/// An artefact, full screen. The bar has Back, its name, ask and its options.
struct ArtefactView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let artefactId: String

    var body: some View {
        if let info = store.artefact(artefactId) {
            // A new version, or a move, reads the file again.
            DocumentBody(
                channelId: info.channelId, path: info.path, version: info.version, artefactId: artefactId)
                .framed(.artefact(artefactId)) {
                    if nav.asking == artefactId {
                        VStack(spacing: 6) {
                            talk(info.channelId)
                            MessageBox(to: .artefact(artefactId), hint: "Ask about this, or for a change", takesFocus: true)
                        }
                    }
                }
        } else {
            PageScroll {
                PageHead(title: "Artefact")
                QuietLine("It was removed.")
            }
            .framed(.artefact(artefactId))
        }
    }

    /// What was asked about it, over the box.
    @ViewBuilder private func talk(_ channelId: String) -> some View {
        let lines = store.read([]) { $0.artefactTalk(artefactId: artefactId) }
        if !lines.isEmpty {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(lines, id: \.id) { FeedRow(channelId: channelId, line: $0) }
                }
                .padding(12)
            }
            .defaultScrollAnchor(.bottom)
            .frame(maxHeight: 220)
            .floating(RoundedRectangle(cornerRadius: 20, style: .continuous))
        }
    }
}

/// A file that was sent and is no artefact.
struct FileView: View {
    let channelId: String
    let path: String

    var body: some View {
        DocumentBody(channelId: channelId, path: path, version: 0)
            .framed(.file(channel: channelId, path: path))
    }
}

/// A file's words, page, table or picture. The laptop reads it.
///
/// Markdown and tables are drawn by Inkuno's reader and a picture by Inkuno's viewer (its Swift
/// package InkunoMarkdown). An HTML page and a drawing (SVG) draw as themselves (`WebPage`).
struct DocumentBody: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String
    let path: String
    let version: UInt32
    var artefactId: String?
    @State private var reader = MarkdownReaderController()
    @State private var watch = ScrollWatch()

    var body: some View {
        let doc = store.document.flatMap { $0.channel == channelId && $0.path == path ? $0 : nil }
        content(doc?.state)
            .task(id: "\(channelId)/\(path)#\(version)") {
                store.lendPictures(to: reader, channel: channelId, page: path)
                reader.onOpenLink = { [nav, store, channelId, path] link, _ in
                    guard link.kind == .note else { return }
                    nav.openFile(
                        documentLinked(page: path, link: link.target), channel: channelId, store: store)
                }
                store.openDocument(channel: channelId, path: path, artefact: artefactId)
            }
            .onDisappear {
                if store.document?.channel == channelId, store.document?.path == path {
                    store.closeDocument()
                }
            }
    }

    @ViewBuilder private func content(_ state: OpenedDocument.State?) -> some View {
        switch state {
        case .ready(let text):
            if documentIsHtml(path: path) || documentIsSvg(path: path) {
                WebPage(channelId: channelId, path: path, text: text)
                    .accessibilityIdentifier("document.page")
            } else if documentReadsAsPage(path: path) {
                MarkdownReaderView(
                    controller: reader, text: documentTextToShow(path: path, text: text), mode: .read)
                    .padding(.horizontal, 16)
                    .onAppear {
                        reader.textView.backgroundColor = .clear
                        watch.follow(reader.textView, nav: nav)
                    }
                    .accessibilityIdentifier("document.text")
            } else {
                ScrollView {
                    Text(text)
                        .font(.system(.footnote, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                        .makesRoom()
                }
                .accessibilityIdentifier("document.text")
            }
        case .picture(let data):
            if let image = UIImage(data: data) {
                PictureViewer(image: image, name: documentName(path: path))
                    .id(path)
                    // A picture doesn't scroll: a tap puts the bar away and brings it back.
                    .onTapGesture { nav.putBar(away: !nav.barAway) }
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel(documentName(path: path))
                    .accessibilityIdentifier("document.picture")
            } else {
                note("\(documentName(path: path)) can't be shown.")
            }
        case .video(let file):
            VideoBody(file: file)
        case .refused(let reason):
            note("\(documentName(path: path)) can't be opened. \(reason)")
        case .loading, nil:
            note("Opening \(documentName(path: path))…")
        }
    }

    private func note(_ text: String) -> some View {
        QuietLine(text)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// A video, played from the phone's own copy.
private struct VideoBody: View {
    let file: URL
    @State private var player: AVPlayer?
    @State private var plays = true

    var body: some View {
        Group {
            if plays {
                VideoPlayer(player: player)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("document.video")
            } else {
                QuietLine("This iPhone can't play \(file.lastPathComponent). Share it to open it elsewhere.")
                    .padding(16)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .task(id: file) {
            let video = AVURLAsset(url: file)
            plays = (try? await video.load(.isPlayable)) ?? false
            player = plays ? AVPlayer(playerItem: AVPlayerItem(asset: video)) : nil
        }
        .onDisappear { player?.pause() }
    }
}

// MARK: A context

/// What an agent remembers: what always stays, what is pinned, this conversation, and the
/// checkpoints to go back to.
struct ContextView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String

    var body: some View {
        let page = store.read(nil) { Optional($0.contextPage(channelId: channelId)) }
        let channel = store.channel(channelId)
        PageScroll {
            PageHead(
                title: "Context",
                line: [channel?.emoji ?? "", channel?.name ?? ""].filter { !$0.isEmpty }.joined(separator: " "))
            OfflineLine()
            if let page {
                QuietLine(page.about)
                HStack(spacing: 8) {
                    Button("Start fresh") { act(.startFresh) }
                        .buttonStyle(WideButton(look: .main))
                        .disabled(page.talk.isEmpty)
                        .accessibilityIdentifier("context.fresh")
                    Button("Save a checkpoint") { act(.saveCheckpoint) }
                        .buttonStyle(WideButton())
                        .disabled(page.talk.isEmpty && page.pinned.isEmpty)
                        .accessibilityIdentifier("context.save")
                }
                .padding(.top, 4)
                PartHead(title: "Always")
                always
                PartHead(title: "Pinned", count: page.pinned.isEmpty ? nil : page.pinned.count)
                if page.pinned.isEmpty {
                    QuietLine(page.pinHint)
                } else {
                    CardList(items: page.pinned) { row($0) }
                }
                if !page.talk.isEmpty {
                    PartHead(title: "This conversation", count: page.talk.count)
                    CardList(items: page.talk) { row($0) }
                }
                if !page.checkpoints.isEmpty {
                    PartHead(title: "Checkpoints", count: page.checkpoints.count)
                    CardList(items: page.checkpoints) { checkpoint($0) }
                }
            }
        }
        .framed(.context(channelId))
    }

    private func act(_ action: MenuAction) {
        store.tell { try $0.act(node: .channel(channelId), action: action) }
    }

    private var always: some View {
        Button { nav.open(.instructions(channelId)) } label: {
            HStack(spacing: 11) {
                Image(systemName: "gearshape").foregroundStyle(Palette.faint).frame(width: 24)
                words("Instructions", "What the agent is told every time")
                Spacer(minLength: 4)
                Text("Edit").font(.subheadline).foregroundStyle(Palette.accent)
            }
            .rowRoom()
        }
        .buttonStyle(.plain)
        .cardBack()
        .accessibilityIdentifier("context.instructions")
    }

    private func words(_ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.callout.weight(.medium)).foregroundStyle(Palette.text).lineLimit(1)
            Text(detail).font(.footnote).foregroundStyle(Palette.muted).lineLimit(1)
        }
    }

    private func row(_ item: ContextRow) -> some View {
        HStack(spacing: 0) {
            Button { open(item) } label: {
                HStack(spacing: 11) {
                    if let mark = item.mark {
                        MarkView(mark: mark).frame(width: 24)
                    } else if !item.tag.isEmpty {
                        KindTag(tag: item.tag, kind: store.artefact(item.id)?.row.kind ?? .other)
                    } else {
                        Image(systemName: "bubble.left").foregroundStyle(Palette.faint).frame(width: 24)
                    }
                    words(item.title, item.detail)
                    Spacer(minLength: 0)
                }
                .padding(.leading, 14)
                .padding(.vertical, 9)
                .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!item.opens)
            PinButton(channelId: channelId, kind: item.kind, id: item.id, on: item.pinned)
            Button {
                store.tell { try $0.forget(channelId: channelId, kind: item.kind, id: item.id) }
            } label: {
                Image(systemName: "xmark")
                    .font(.footnote)
                    .foregroundStyle(Palette.faint)
                    .frame(width: 40, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Remove from context")
            .accessibilityIdentifier("context.forget")
        }
    }

    private func open(_ item: ContextRow) {
        switch item.kind {
        case .task: nav.open(.task(item.id))
        case .artefact: nav.open(.artefact(item.id))
        case .talk: break
        }
    }

    private func checkpoint(_ item: CheckpointRow) -> some View {
        let node = MenuNode.checkpoint(channel: channelId, id: item.id)
        return HStack(spacing: 8) {
            Image(systemName: "bookmark").foregroundStyle(Palette.faint).frame(width: 24)
            words(item.name, item.detail)
            Spacer(minLength: 4)
            Button("Go back") { store.tell { try $0.act(node: node, action: .goBack) } }
                .buttonStyle(WideButton(wide: false))
                .accessibilityIdentifier("checkpoint.back")
            MoreButton(node: node)
        }
        .padding(.leading, 14)
        .padding(.vertical, 6)
        .nodeMenu(node)
    }
}
