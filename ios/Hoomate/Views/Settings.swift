import HoomateCore
import SwiftUI
import UIKit

/// One page in Settings, from the core's list (the Mac adds General and Keyboard).
struct SettingsSection: Identifiable {
    let id: String
    let emoji: String
    let name: String

    static let all = phoneSettingsPages().map { SettingsSection(id: $0.id, emoji: $0.emoji, name: $0.name) }

    static func named(_ id: String) -> SettingsSection? { all.first { $0.id == id } }
}

/// The settings' lists, under the page's own name.
private struct SettingsList<Content: View>: View {
    let page: Page
    let title: String
    var emoji = ""
    var line = ""
    @ViewBuilder var content: Content

    var body: some View {
        List {
            PageHead(title: title, emoji: emoji, line: line)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            content.listRowBackground(Palette.card)
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .contentMargins(.top, 0, for: .scrollContent)
        .listSectionSpacing(16)
        .scrollDismissesKeyboard(.interactively)
        .framed(page)
    }
}

/// A row that opens a page.
private struct OpenRow<Content: View>: View {
    @Environment(Nav.self) private var nav
    let page: Page
    let id: String
    @ViewBuilder var content: Content

    var body: some View {
        Button { nav.open(page) } label: {
            HStack(spacing: 10) {
                content
                Spacer(minLength: 6)
                Chevron()
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }
}

/// Settings: a list of sections, each a page of its own.
struct SettingsView: View {
    var body: some View {
        SettingsList(page: .settings, title: "Settings") {
            Section {
                ForEach(SettingsSection.all) { section in
                    OpenRow(page: .section(section.id), id: "settings.\(section.id)") {
                        Text(section.emoji)
                        Text(section.name)
                    }
                }
            }
        }
    }
}

/// One settings section's page.
struct SettingsSectionView: View {
    let sectionId: String

    var body: some View {
        let section = SettingsSection.named(sectionId)
        SettingsList(
            page: .section(sectionId), title: section?.name ?? "Settings", emoji: section?.emoji ?? ""
        ) {
            switch sectionId {
            case "workstation": WorkstationPage()
            case "permissions": PermissionsPage()
            case "channels": ChannelsPage()
            case "appearance": AppearancePage()
            case "about": AboutPage()
            default: HostSettingsPage(sectionId: sectionId)
            }
        }
    }
}

/// The laptop this phone talks to, and pairing again.
private struct WorkstationPage: View {
    @Environment(Store.self) private var store
    @State private var confirming = false

    var body: some View {
        Group {
            Section {
                InfoRow(label: "Host", value: store.hostName.isEmpty ? "Not known yet" : store.hostName)
                ForEach(store.health, id: \.name) { InfoRow(label: $0.name, value: $0.line) }
                if store.offline { InfoRow(label: "Connection", value: connection) }
                InfoRow(label: "Version", value: known(store.hostVersions.host))
            }
            Section {
                Button("Pair again", role: .destructive) { confirming = true }
                    .accessibilityIdentifier("settings.pairagain")
                    .confirmationDialog("Forget this laptop and pair again?", isPresented: $confirming, titleVisibility: .visible) {
                        Button("Pair again", role: .destructive) { store.unpair() }
                    }
            } footer: {
                Text("Forgets this laptop on the phone. Paste a new line from `hoomate pair` to pair again.")
            }
        }
    }

    private func known(_ v: String) -> String { v.isEmpty ? "Not known yet" : v }

    /// The same words as the Mac's settings.
    private var connection: String { connLine(state: store.conn) }
}

/// What the phone itself uses, and what the laptop waits for. Only the laptop's own hoomate can allow
/// the laptop's.
private struct PermissionsPage: View {
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL

    var body: some View {
        Section {
            if store.needs.isEmpty {
                Text("hoomate needs nothing from this iPhone or your laptop now.")
                    .foregroundStyle(Palette.muted)
                    .accessibilityIdentifier("settings.needs")
            }
            ForEach(store.needs, id: \.id) { need in
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(need.name)
                        Spacer(minLength: 8)
                        Text(need.stands).foregroundStyle(need.allowed ? Palette.green : Palette.amber)
                    }
                    Text(need.words).font(.footnote).foregroundStyle(Palette.muted)
                    if need.inSettings {
                        Button("Open Settings") {
                            if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                        }
                        .font(.callout.weight(.semibold))
                        .padding(.top, 4)
                    }
                }
                .accessibilityIdentifier("need.\(need.id)")
            }
        }
    }
}

/// Versions: this app, the host and its hoocode.
private struct AboutPage: View {
    @Environment(Store.self) private var store

    var body: some View {
        Group {
            Section {
                InfoRow(label: "This app", value: "hoomate-ios \(Store.version)")
                InfoRow(label: "hoomate host", value: store.hostVersions.host.isEmpty ? "Not known yet" : store.hostVersions.host)
                InfoRow(label: "hoocode", value: store.hostVersions.hoocode.isEmpty ? "Not known yet" : store.hostVersions.hoocode)
            } footer: {
                Text("Settings that apply to every device are saved on the host.")
            }
        }
    }
}

/// Every group with its channels, new groups and channels, and what is archived.
private struct ChannelsPage: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav

    var body: some View {
        let groups = store.groupEdits
        ForEach(store.groups, id: \.id) { group in
            Section {
                ForEach(group.channels, id: \.id) { channel in
                    OpenRow(page: .channelSettings(channel.id), id: "settings.channel.\(channel.name)") {
                        Text(channel.emoji)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(channel.name)
                            Text(store.channelEdit(channel.id)?.folder ?? "")
                                .font(.caption.monospaced())
                                .foregroundStyle(Palette.muted)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }
                }
                if group.channels.isEmpty { QuietLine("No channels yet") }
            } header: {
                if !group.name.isEmpty {
                    HStack {
                        Text("\(group.emoji) \(group.name)")
                        Spacer()
                        MoreButton(node: .group(group.id))
                    }
                    .textCase(nil)
                }
            }
        }
        Section {
            Button("New channel") { nav.show(.newChannel(group: nil, chat: nil)) }
            Button("New group") { nav.show(.newGroup) }
        }
        .foregroundStyle(Palette.accent)
        let archivedGroups = groups.filter(\.archived)
        let archivedChannels = store.archivedChannels
        if !archivedGroups.isEmpty || !archivedChannels.isEmpty {
            Section {
                ForEach(archivedGroups, id: \.id) { group in
                    restore("\(group.emoji) \(group.name)", "Group") {
                        var g = group
                        g.archived = false
                        store.save(g)
                    }
                }
                ForEach(archivedChannels, id: \.id) { channel in
                    if groups.first(where: { $0.id == channel.groupId })?.archived ?? false {
                        restore("\(channel.emoji) \(channel.name)", "Restore its group first", nil)
                    } else {
                        restore("\(channel.emoji) \(channel.name)", "") {
                            var c = channel
                            c.archived = false
                            store.save(c)
                        }
                    }
                }
            } header: {
                Text("Archived").textCase(nil)
            }
        }
    }

    private func restore(_ name: String, _ note: String, _ action: (() -> Void)?) -> some View {
        HStack(spacing: 8) {
            Text(name)
            if !note.isEmpty { Text(note).font(.caption).foregroundStyle(Palette.muted) }
            Spacer()
            if let action { WordButton("Restore", id: "settings.restore", action: action) }
        }
    }
}

/// Settings kept on this phone only.
private struct AppearancePage: View {
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var store = store
        Group {
            Section {
                Picker("Theme", selection: $store.theme) {
                    ForEach(["System", "Light", "Dark"], id: \.self) { Text($0) }
                }
                .accessibilityIdentifier("settings.theme")
                Toggle(isOn: $store.useEmoji) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Use emoji for states")
                        Text("Off: coloured dots.").font(.caption).foregroundStyle(Palette.muted)
                    }
                }
                .accessibilityIdentifier("settings.emoji")
            } footer: {
                Text("These are kept on this phone only.")
            }
        }
    }
}

/// Agents, Approvals and Notifications: the host's own settings, shared with the Mac. A toggle
/// or a pick saves at once; a box saves on Return.
private struct HostSettingsPage: View {
    @Environment(Store.self) private var store
    let sectionId: String
    @State private var draft: HostSettings?
    @State private var quietFrom = "22:00"
    @State private var quietTo = "07:00"

    var body: some View {
        Group {
            if let settings = draft {
                switch sectionId {
                case "agents": agents(settings)
                case "approvals": approvals(settings)
                default: notifications(settings)
                }
            } else {
                Text("Waiting for your laptop's settings.").foregroundStyle(Palette.muted)
            }
            if sectionId == "notifications" {
                MorningLineSection()
            }
        }
        .onAppear(perform: load)
        .onChange(of: store.revision) { _, _ in
            if store.hostSettings != draft { load() }
        }
    }

    private func load() {
        draft = store.hostSettings
        quietFrom = draft?.quietFrom ?? "22:00"
        quietTo = draft?.quietTo ?? "07:00"
    }

    private func save() {
        guard let draft else { return }
        if !store.save(draft) { load() }
    }

    /// A binding into the draft that saves the whole settings on every change.
    private func bind<T>(_ key: WritableKeyPath<HostSettings, T>) -> Binding<T> {
        Binding(
            get: { draft![keyPath: key] },
            set: { value in
                draft![keyPath: key] = value
                save()
            })
    }

    /// A binding into the draft that saves only when the box is done (Return).
    private func edit(_ key: WritableKeyPath<HostSettings, String>) -> Binding<String> {
        Binding(get: { draft![keyPath: key] }, set: { draft![keyPath: key] = $0 })
    }

    @ViewBuilder private func agents(_ s: HostSettings) -> some View {
        Section {
            Toggle(isOn: bind(\.startWithoutAsking)) {
                Labelled("Channel agent starts tasks without asking", help: "Off: it offers to start a task or just answer first.")
            }
            .accessibilityIdentifier("settings.autostart")
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Show")
                    Text("Final answer: each turn's last words, no code or commands.")
                        .font(.footnote)
                        .foregroundStyle(Palette.muted)
                }
                Spacer()
                Picker("Show", selection: bind(\.postEveryStep)) {
                    Text("Final answer").tag(false)
                    Text("Every step").tag(true)
                }
                .labelsHidden()
                .pickerStyle(.menu)
                .accessibilityIdentifier("settings.show")
            }
        }
        Section {
            Picker("Default model", selection: bind(\.model)) {
                ForEach(store.modelChoices, id: \.value) { c in
                    Text(c.label).tag(c.value.isEmpty ? String?.none : String?.some(c.value))
                }
                if let m = s.model, !store.modelChoices.contains(where: { $0.value == m }) {
                    Text(store.modelLabel(m)).tag(String?.some(m))
                }
            }
            Picker("Reasoning effort", selection: bind(\.effort)) {
                Text("Model default").tag(String?.none)
                ForEach(store.effortChoices(s.model), id: \.value) { c in
                    Text(c.label).tag(String?.some(c.value))
                }
            }
        }
        Section {
            Stepper(value: bind(\.maxRunning), in: 1...16) {
                Labelled("Tasks running at once: \(s.maxRunning)", help: "No limit per channel. Tasks waiting on you or stopped free their place; the rest queue.")
            }
            .accessibilityIdentifier("settings.running")
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Close idle sessions after")
                    Text("A closed session resumes when the task gets a message.")
                        .font(.footnote)
                        .foregroundStyle(Palette.muted)
                }
                Spacer()
                Picker("Close idle sessions after", selection: bind(\.idleMinutes)) {
                    ForEach(idleChoices(), id: \.minutes) { c in Text(c.label).tag(c.minutes) }
                }
                .labelsHidden()
                .pickerStyle(.menu)
            }
            Picker(selection: bind(\.keepChats)) {
                ForEach(Array(keepChatsLabels().enumerated()), id: \.offset) { index, label in
                    Text(label).tag(UInt32(index))
                }
            } label: {
                Labelled("A chat archives itself after", help: "Counted from its last message. Nothing in it is lost.")
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("settings.keepchats")
            Picker(selection: bind(\.missed)) {
                ForEach(Array(missedLabels().enumerated()), id: \.offset) { index, label in
                    Text(label).tag(UInt32(index))
                }
            } label: {
                Labelled("When the laptop was asleep at a scheduled time")
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("settings.missed")
        }
    }

    @ViewBuilder private func approvals(_ s: HostSettings) -> some View {
        Section {
            Picker("When a task wants to run a command or change files", selection: bind(\.ask)) {
                ForEach(askChoices(), id: \.label) { c in Text(c.label).tag(c.choice) }
            }
            .pickerStyle(.inline)
        } footer: {
            Text(askChoices().first { $0.choice == s.ask }?.help ?? "")
        }
        Section {
            ForEach(Array(alwaysAskLabels().enumerated()), id: \.offset) { i, label in
                Toggle(label, isOn: Binding(
                    get: { s.alwaysAsk.indices.contains(i) && s.alwaysAsk[i] },
                    set: { on in
                        guard draft?.alwaysAsk.indices.contains(i) == true else { return }
                        draft!.alwaysAsk[i] = on
                        save()
                    }))
            }
        } header: {
            Text("Always ask before").textCase(nil)
        } footer: {
            Text("The agent is told to ask first before these steps. hoocode doesn't enforce this.")
        }
        Section {
            Picker("File access", selection: bind(\.files)) {
                ForEach(filesChoices(), id: \.label) { c in Text(c.label).tag(c.choice) }
            }
        } footer: {
            Text("File access limits what hoocode's own file edits can change. It does not limit shell commands. Channels can set their own approvals on the Mac.")
        }
    }

    @ViewBuilder private func notifications(_ s: HostSettings) -> some View {
        Section {
            TextField("Server, such as https://ntfy.sh", text: edit(\.ntfyServer))
                .textInputAutocapitalization(.never)
                .keyboardType(.URL)
                .autocorrectionDisabled()
                .onSubmit(save)
                .accessibilityIdentifier("settings.ntfyserver")
            TextField("Topic (your phone subscribes to it)", text: edit(\.ntfyTopic))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .onSubmit(save)
        } header: {
            Text("Phone alerts through ntfy").textCase(nil)
        } footer: {
            Text("Sent by your laptop when a task needs you. Anyone who knows the topic can read the alerts, so pick a long random one. Press Return to save.")
        }
        Section {
            Toggle("Quiet hours", isOn: Binding(
                get: { s.quietFrom != nil },
                set: { on in
                    draft!.quietFrom = on ? quietFrom : nil
                    draft!.quietTo = on ? quietTo : nil
                    save()
                }))
            if s.quietFrom != nil {
                LabeledContent("From") {
                    TextField("22:00", text: $quietFrom)
                        .multilineTextAlignment(.trailing)
                        .keyboardType(.numbersAndPunctuation)
                        .onSubmit(saveQuiet)
                }
                LabeledContent("To") {
                    TextField("07:00", text: $quietTo)
                        .multilineTextAlignment(.trailing)
                        .keyboardType(.numbersAndPunctuation)
                        .onSubmit(saveQuiet)
                }
            }
        } footer: {
            Text("No phone alerts between these times, on your laptop's clock.")
        }
    }

    private func saveQuiet() {
        draft?.quietFrom = quietFrom
        draft?.quietTo = quietTo
        save()
    }
}

/// Notifications › Morning line in Home: kept on this phone only.
private struct MorningLineSection: View {
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var store = store
        Section {
            Picker("Morning line in Home", selection: $store.morningHour) {
                Text("Off").tag(-1)
                ForEach([7, 8, 9], id: \.self) { hour in Text("0\(hour):00").tag(hour) }
            }
            .accessibilityIdentifier("settings.morning")
        } footer: {
            Text("Home starts with how your tasks stand, from this time until noon. Kept on this phone only.")
        }
    }
}

/// A setting's words with a grey line of help under them.
private struct Labelled: View {
    let title: String
    let help: String?

    init(_ title: String, help: String? = nil) {
        self.title = title
        self.help = help
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            if let help { Text(help).font(.caption).foregroundStyle(Palette.muted) }
        }
    }
}

/// A channel's or a chat's settings: its name, what it is for, group, folder, instructions, model,
/// the line that opens its agent in hoocode, and archiving or deleting it.
struct ChannelSettingsView: View {
    @Environment(Store.self) private var store
    @Environment(Nav.self) private var nav
    let channelId: String
    @State private var about = ""
    @State private var copied = false

    var body: some View {
        let info = store.channel(channelId)
        let node = MenuNode.channel(channelId)
        SettingsList(
            page: .channelSettings(channelId), title: info?.name ?? "Channel", emoji: info?.emoji ?? "",
            line: info?.chat == true ? "Chat settings" : "Channel settings"
        ) {
            if let info, info.live, let edit = store.channelEdit(channelId) {
                let lines = store.menu(node)
                Section {
                    OpenRow(page: .files(channelId), id: "channelsettings.artefacts") {
                        Text("Artefacts")
                        Spacer()
                        Text("\(info.artefacts)").foregroundStyle(Palette.muted)
                    }
                    OpenRow(page: .context(channelId), id: "channelsettings.context") {
                        Labelled("Context", help: info.contextLine)
                    }
                    OpenRow(page: .instructions(channelId), id: "channelsettings.instructions") {
                        Labelled("Standing instructions", help: instructionsLine)
                    }
                }
                Section {
                    if can(.rename, lines) {
                        value("Name", info.name, id: "channelsettings.name") { nav.show(.name(node)) }
                    }
                    if can(.changeEmoji, lines) {
                        value("Emoji", info.emoji, id: "channelsettings.emoji") { nav.show(.emoji(node)) }
                    }
                    if can(.moveTo, lines) {
                        value("Group", info.group, id: "channelsettings.group") { nav.show(.move(node)) }
                    }
                    if !info.chat {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("What it is for")
                            TextField("Shown under its name", text: $about)
                                .foregroundStyle(Palette.muted)
                                .submitLabel(.done)
                                .onSubmit {
                                    guard var e = store.channelEdit(channelId) else { return }
                                    e.description = about
                                    store.save(e)
                                }
                                .accessibilityIdentifier("channelsettings.description")
                        }
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Folder")
                            Text(edit.folder)
                                .font(.caption.monospaced())
                                .foregroundStyle(Palette.muted)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .textSelection(.enabled)
                        }
                    }
                }
                Section {
                    Picker("Model", selection: binding(edit, \.model)) {
                        Text("Host default").tag(String?.none)
                        ForEach(store.modelChoices.filter { !$0.value.isEmpty }, id: \.value) { c in
                            Text(c.label).tag(String?.some(c.value))
                        }
                    }
                    Picker("Reasoning effort", selection: binding(edit, \.effort)) {
                        Text("Host default").tag(String?.none)
                        ForEach(store.effortChoices(edit.model), id: \.value) { c in
                            Text(c.label).tag(String?.some(c.value))
                        }
                    }
                }
                if !info.session.isEmpty {
                    Section {
                        HStack(spacing: 8) {
                            Text(info.session)
                                .font(.caption.monospaced())
                                .foregroundStyle(Palette.muted)
                                .textSelection(.enabled)
                            Spacer()
                            WordButton(copied ? "Copied" : "Copy", id: "channelsettings.copysession") {
                                UIPasteboard.general.string = info.session
                                copied = true
                            }
                        }
                    } header: {
                        Text("Open in hoocode").textCase(nil)
                    } footer: {
                        Text("For people who use hoocode in a terminal.")
                    }
                }
                Section {
                    if can(.makeChannel, lines) {
                        Button("Make it a channel") { nav.show(.newChannel(group: nil, chat: channelId)) }
                            .foregroundStyle(Palette.accent)
                    }
                    ForEach(lines.filter { $0.action == .archive || $0.action == .delete }, id: \.label) { line in
                        Button(line.label) { put(line.action, away: node) }
                            .foregroundStyle(line.danger ? Palette.red : Palette.text)
                            .disabled(!line.enabled)
                            .accessibilityIdentifier("channelsettings.\(line.action == .archive ? "archive" : "delete")")
                    }
                } footer: {
                    if can(.archive, lines) {
                        Text("Archive keeps everything, and Settings, Channels brings it back.")
                    }
                }
            } else {
                Text("It is archived. Settings, Channels brings it back.").foregroundStyle(Palette.muted)
            }
        }
        .onAppear {
            about = store.channelEdit(channelId)?.description ?? ""
            store.readInstructions(channelId)
        }
    }

    private func can(_ action: MenuAction, _ lines: [MenuLine]) -> Bool {
        lines.contains { $0.action == action && $0.enabled }
    }

    private func put(_ action: MenuAction, away node: MenuNode) {
        guard store.tell({ try $0.act(node: node, action: action) }) else { return }
        // Its pages are gone with it.
        while let last = nav.path.last, last != .section("channels") { nav.path.removeLast() }
    }

    private func value(
        _ name: String, _ value: String, id: String, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack {
                Text(name)
                Spacer(minLength: 12)
                Text(value).foregroundStyle(Palette.muted).lineLimit(1)
                Chevron()
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }

    private var instructionsLine: String {
        guard let current = store.instructions[channelId] else { return "What the agent is told every time" }
        let text = current.text.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? "None yet" : text
    }

    /// A binding to one field of the channel that saves the channel when it changes.
    private func binding<T>(_ edit: ChannelEdit, _ key: WritableKeyPath<ChannelEdit, T>) -> Binding<T> {
        Binding(
            get: { (store.channelEdit(channelId) ?? edit)[keyPath: key] },
            set: { value in
                var e = store.channelEdit(channelId) ?? edit
                e[keyPath: key] = value
                store.save(e)
            })
    }
}

/// What every task in a channel reads: its AGENTS.md.
struct InstructionsView: View {
    @Environment(Store.self) private var store
    let channelId: String
    @State private var text = ""
    /// What the laptop has; none until it was read.
    @State private var kept: String?

    var body: some View {
        let current = store.instructions[channelId]
        let changed = kept != nil && kept != text
        VStack(alignment: .leading, spacing: 8) {
            PageHead(title: "Instructions", line: "Every task here reads these.") {
                Button("Save") {
                    if store.writeInstructions(channelId, text: text) {
                        kept = text
                        store.say("Saved.")
                    }
                }
                .fontWeight(.semibold)
                .foregroundStyle(changed ? Palette.accent : Palette.faint)
                .frame(minWidth: 44, minHeight: 44)
                .disabled(!changed)
                .accessibilityIdentifier("instructions.save")
            }
            TextEditor(text: $text)
                .font(.callout.monospaced())
                .scrollContentBackground(.hidden)
                .padding(8)
                .cardBack()
                .accessibilityIdentifier("instructions.text")
            if let current {
                Text(current.path)
                    .font(.caption.monospaced())
                    .foregroundStyle(Palette.faint)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .padding(.horizontal, 16)
        .framed(.instructions(channelId))
        .onAppear {
            store.readInstructions(channelId)
            if let current { load(current) }
        }
        .onChange(of: current) { _, new in
            if kept == nil, let new { load(new) }
        }
    }

    private func load(_ current: Instructions) {
        text = current.text
        kept = current.text
    }
}

/// A label on the left and its value on the right.
private struct InfoRow: View {
    let label: String
    let value: String

    var body: some View {
        LabeledContent(label) {
            Text(value).multilineTextAlignment(.trailing)
        }
    }
}
