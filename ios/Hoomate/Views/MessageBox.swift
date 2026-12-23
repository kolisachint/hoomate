import HoomateCore
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Where a box's words go.
enum BoxTarget: Hashable {
    /// Starts a chat.
    case newChat
    case chat(String)
    case channel(String)
    case task(String)
    case artefact(String)

    /// The key its draft is kept under.
    var draft: String {
        switch self {
        case .newChat: "new"
        case .chat(let id), .channel(let id): id
        case .task(let id): "task:\(id)"
        case .artefact(let id): "artefact:\(id)"
        }
    }

    /// Files go with the words.
    var takesFiles: Bool {
        if case .artefact = self { return false }
        return true
    }
}

/// A file picked to send.
struct PickedFile: Identifiable, Equatable {
    let id = UUID()
    let name: String
    let data: Data

    var toSend: FileToSend { FileToSend(name: name, bytes: data) }
}

/// The box: ＋, the words, the clock in a channel, and Send. Words with a time in them ("every
/// weekday at 7, …") show the time over the box, and Send schedules them.
struct MessageBox: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let to: BoxTarget
    let hint: String
    @Binding var replyTo: Reply?
    /// The keyboard comes up with the box.
    var takesFocus = false

    /// What the person chose about the time in this box, over what the words say.
    private enum When: Equatable {
        case words
        case now
        case at(Rule)
    }

    @State private var files: [PickedFile] = []
    @State private var when: When = .words
    @State private var who: WhoDecides = .auto
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingPhotos = false
    @State private var choosingFiles = false
    @FocusState private var focused: Bool

    init(to: BoxTarget, hint: String, replyTo: Binding<Reply?> = .constant(nil), takesFocus: Bool = false) {
        self.to = to
        self.hint = hint
        _replyTo = replyTo
        self.takesFocus = takesFocus
    }

    private var text: Binding<String> {
        Binding(
            get: { store.drafts[to.draft] ?? "" },
            set: { words in
                store.drafts[to.draft] = words
                if words.isEmpty { when = .words }
            })
    }

    private var words: String { text.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var canSend: Bool { !words.isEmpty || !files.isEmpty }

    /// Only a channel schedules and has a choice of who decides, and not while a task is answered.
    private var channel: String? {
        if case .channel(let id) = to, replyTo == nil { return id }
        return nil
    }

    private var timeInWords: BoxTime? {
        guard channel != nil else { return nil }
        return store.read(nil) { $0.timeIn(text: words) }
    }

    /// When the words go out: what the person chose, else the time they wrote.
    private var rule: Rule? {
        guard channel != nil else { return nil }
        switch when {
        case .now: return nil
        case .at(let rule): return rule
        case .words: return timeInWords?.rule
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            above
            bar
        }
        .photosPicker(
            isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10, matching: .images
        )
        .fileImporter(
            isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true
        ) { result in
            if let picked = readPicked(result, after: files, store: store) { files += picked }
        }
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { @MainActor in
                let picked = await readPhotos(items, after: files, store: store)
                files.append(contentsOf: picked)
            }
        }
        .onChange(of: replyTo) { _, reply in if reply != nil { focused = true } }
        .onAppear { if takesFocus { focused = true } }
    }

    /// What goes with the words: the task they answer, files, a time, who decides.
    @ViewBuilder private var above: some View {
        if let replyTo {
            chip("To: \(replyTo.title)", icon: "arrowshape.turn.up.left", off: "Don't reply to this task") {
                self.replyTo = nil
            }
        }
        if !files.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(files) { file in
                        chip(
                            file.name, icon: isPicture(name: file.name) ? "photo" : "paperclip",
                            off: "Remove \(file.name)"
                        ) { files.removeAll { $0.id == file.id } }
                    }
                }
            }
            .accessibilityIdentifier("box.files")
        }
        if let rule {
            chip(store.read("") { $0.ruleLabel(rule: rule) }, icon: "clock", off: "Send now instead") {
                when = .now
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("box.when")
        } else if channel != nil, who != .auto {
            chip(whoDecidesLabel(who: who), icon: "person", off: whoDecidesLabel(who: .auto)) { who = .auto }
        }
    }

    private func chip(_ words: String, icon: String, off: String, action: @escaping () -> Void) -> some View {
        HStack(spacing: 6) {
            Image(systemName: icon).foregroundStyle(Palette.accent).accessibilityHidden(true)
            Text(words).lineLimit(1)
            Button(action: action) {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Palette.muted)
                    .frame(width: 30, height: 34)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(off)
        }
        .font(.footnote.weight(.medium))
        .padding(.leading, 12)
        .floating(Capsule())
    }

    private var bar: some View {
        HStack(alignment: .bottom, spacing: 2) {
            if to.takesFiles { plus } else { Color.clear.frame(width: 8, height: 1) }
            TextField(replyTo == nil ? hint : "Reply to the task", text: text, axis: .vertical)
                .font(.callout)
                .lineLimit(1...6)
                .focused($focused)
                .padding(.vertical, 12)
                .frame(minHeight: 46)
                .accessibilityIdentifier("box.field")
            if channel != nil { clock }
            if focused, !canSend { hideKeyboard } else { send }
        }
        .padding(.horizontal, 3)
        .background(RoundedRectangle(cornerRadius: 26, style: .continuous).fill(Palette.card))
        .overlay(
            RoundedRectangle(cornerRadius: 26, style: .continuous)
                .strokeBorder(focused ? Palette.accent : Palette.border))
        .shadow(color: .black.opacity(0.08), radius: 10, y: 3)
    }

    private func icon(_ name: String, on: Bool = false) -> some View {
        Image(systemName: name)
            .font(.system(size: 19))
            .foregroundStyle(on ? Palette.accent : Palette.muted)
            .frame(width: 42, height: 46)
            .contentShape(Rectangle())
    }

    private var plus: some View {
        Menu {
            Button { choosingPhotos = true } label: { Label("Photos", systemImage: "photo.on.rectangle") }
            Button { choosingFiles = true } label: { Label("Files", systemImage: "folder") }
            if channel != nil {
                Picker("Who decides", selection: $who) {
                    ForEach([WhoDecides.auto, .answer, .task], id: \.self) {
                        Text(whoDecidesLabel(who: $0)).tag($0)
                    }
                }
            }
        } label: {
            icon("plus")
        }
        .accessibilityLabel(channel == nil ? "Attach" : "Attach, or choose who decides")
        .accessibilityIdentifier("box.plus")
    }

    private var clock: some View {
        Menu {
            if rule != nil {
                Button("Send now") { when = .now }
            }
            ForEach(store.read([]) { $0.quickTimes() }, id: \.label) { quick in
                Button(quick.label) { when = .at(quick.rule) }
            }
            Button("Pick a time…") { pickTime() }
        } label: {
            icon("clock", on: rule != nil)
        }
        .accessibilityLabel("Schedule")
        .accessibilityIdentifier("box.clock")
    }

    /// Nothing to send yet: Send's place puts the keyboard away, and the bar comes back.
    private var hideKeyboard: some View {
        Button { focused = false } label: { icon("keyboard.chevron.compact.down") }
            .buttonStyle(.plain)
            .accessibilityLabel("Hide keyboard")
            .accessibilityIdentifier("box.hidekeyboard")
    }

    private var send: some View {
        Button(action: sendIt) {
            Image(systemName: rule == nil ? "arrow.up" : "checkmark")
                .font(.system(size: 16, weight: .bold))
                .foregroundStyle(canSend ? Palette.onAccent : Palette.faint)
                .frame(width: 36, height: 36)
                .background(Circle().fill(canSend ? Palette.accent : Palette.surface))
                .frame(width: 42, height: 46)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!canSend)
        .accessibilityLabel(rule == nil ? "Send" : "Schedule it")
        .accessibilityIdentifier("box.send")
    }

    private func pickTime() {
        guard let channel else { return }
        let rest = timeInWords?.rest ?? ""
        let form = store.read(nil) {
            Optional($0.scheduleForm(text: rest.isEmpty ? words : rest, channelId: channel, rule: rule))
        }
        if let form { nav.show(.schedule(form, fromBox: channel)) }
    }

    private func sendIt() {
        guard canSend else { return }
        if store.offline {
            store.say(offlineLine())
            return
        }
        let words = words
        let sent = files.map(\.toSend)
        let done: Bool
        switch to {
        case .newChat:
            guard let id = store.startChat(words, files: sent) else { return }
            clear()
            focused = false
            nav.open(.channel(id))
            return
        case .chat(let id):
            done = store.run {
                try $0.write(channelId: id, text: words, taskId: nil, who: .auto, files: sent)
            }
        case .channel(let id):
            if let rule {
                guard files.isEmpty else {
                    store.say(filesCantWait())
                    return
                }
                let rest = timeInWords?.rest ?? ""
                done = store.tell {
                    try $0.schedule(
                        scheduleId: nil, channelId: id, text: rest.isEmpty ? words : rest, rule: rule,
                        post: true)
                }
            } else {
                // Words for a task need no choice of who decides: the task is there.
                let task = replyTo?.task
                let mode = task == nil ? who : .auto
                done = store.run {
                    try $0.write(channelId: id, text: words, taskId: task, who: mode, files: sent)
                }
            }
        case .task(let id):
            done = store.run { try $0.reply(taskId: id, text: words, files: sent) }
        case .artefact(let id):
            done = store.run { try $0.askArtefact(artefactId: id, text: words) }
        }
        if done { clear() }
    }

    private func clear() {
        store.drafts[to.draft] = nil
        files = []
        when = .words
        who = .auto
        replyTo = nil
    }
}

/// ＋ Add: files from the phone become artefacts.
struct AddFilesButton: View {
    @Environment(Store.self) private var store
    let channelId: String?
    @State private var choosing = false
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []

    var body: some View {
        Menu {
            Button { choosing = true } label: { Label("Files", systemImage: "folder") }
            Button { choosingPhotos = true } label: { Label("Photos", systemImage: "photo.on.rectangle") }
        } label: {
            Label("Add", systemImage: "plus")
                .font(.callout.weight(.medium))
                .foregroundStyle(Palette.accent)
                .frame(minHeight: 44)
        }
        .accessibilityLabel("Add files")
        .accessibilityIdentifier("artefacts.add")
        .fileImporter(
            isPresented: $choosing, allowedContentTypes: [.item], allowsMultipleSelection: true
        ) { result in
            if let picked = readPicked(result, after: [], store: store) { add(picked) }
        }
        .photosPicker(
            isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10, matching: .images
        )
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { @MainActor in add(await readPhotos(items, after: [], store: store)) }
        }
    }

    private func add(_ files: [PickedFile]) {
        guard !files.isEmpty else { return }
        store.tell { try $0.addFiles(channelId: channelId, files: files.map(\.toSend)) }
    }
}

/// Reads files from the Files app, checking the sizes before reading each. When one doesn't fit or
/// can't be read, none is taken and a notice says why.
@MainActor
private func readPicked(
    _ result: Result<[URL], Error>, after: [PickedFile], store: Store
) -> [PickedFile]? {
    guard case .success(let urls) = result else {
        store.say("Those files can't be opened.")
        return nil
    }
    var picked: [PickedFile] = []
    for url in urls {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
        let sizes = (after + picked).map { UInt64($0.data.count) } + [UInt64(max(size, 0))]
        if let why = checkFiles(sizes: sizes) {
            store.say(why)
            return nil
        }
        guard let data = try? Data(contentsOf: url) else {
            store.say("\(url.lastPathComponent) can't be read.")
            return nil
        }
        picked.append(PickedFile(name: url.lastPathComponent, data: data))
    }
    return picked
}

/// Photos come as HEIC or the like; the agent reads JPEG.
@MainActor
private func readPhotos(
    _ items: [PhotosPickerItem], after: [PickedFile], store: Store
) async -> [PickedFile] {
    var picked: [PickedFile] = []
    for (i, item) in items.enumerated() {
        if let data = try? await item.loadTransferable(type: Data.self),
           let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.8) {
            picked.append(PickedFile(name: "Photo \(after.count + i + 1).jpg", data: jpeg))
        }
    }
    if picked.count < items.count { store.say("Some photos can't be read.") }
    if let why = checkFiles(sizes: (after + picked).map { UInt64($0.data.count) }) {
        store.say(why)
        return []
    }
    return picked
}
