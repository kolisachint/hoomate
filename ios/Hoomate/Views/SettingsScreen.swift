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

/// Settings: a list of sections, each a page of its own.
struct SettingsScreen: View {
    @Binding var path: [Route]

    var body: some View {
        List {
            Section {
                ForEach(SettingsSection.all) { section in
                    NavigationLink(value: Route.section(section.id)) {
                        Label {
                            Text(section.name)
                        } icon: {
                            Text(section.emoji)
                        }
                    }
                    .accessibilityIdentifier("settings.\(section.id)")
                }
            } footer: {
                Text("General and Keyboard are on the Mac only.")
            }
        }
        .navigationTitle("Settings")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// One settings section's page.
struct SettingsSectionScreen: View {
    let sectionId: String
    @Binding var path: [Route]

    var body: some View {
        let section = SettingsSection.named(sectionId)
        Group {
            switch sectionId {
            case "workstation": WorkstationPage()
            case "channels": ChannelsPage()
            case "appearance": AppearancePage()
            case "about": AboutPage()
            default: HostSettingsPage(sectionId: sectionId)
            }
        }
        .navigationTitle(section.map { "\($0.emoji) \($0.name)" } ?? "Settings")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The laptop this phone talks to, and pairing again.
private struct WorkstationPage: View {
    @Environment(Store.self) private var store
    @State private var confirming = false

    var body: some View {
        List {
            Section {
                InfoRow(label: "Host", value: store.hostName.isEmpty ? "Not known yet" : store.hostName)
                InfoRow(label: "Connection", value: connection)
                InfoRow(label: "hoomate host", value: known(store.hostVersions.host))
                InfoRow(label: "hoocode", value: known(store.hostVersions.hoocode))
            }
            Section {
                Button("Pair again", role: .destructive) { confirming = true }
                    .accessibilityIdentifier("settings.pairagain")
            } footer: {
                Text("Forgets this laptop on the phone. Scan a new code from the Mac to pair.")
            }
        }
        .confirmationDialog("Forget this laptop and pair again?", isPresented: $confirming, titleVisibility: .visible) {
            Button("Pair again", role: .destructive) { store.unpair() }
        }
    }

    private func known(_ v: String) -> String { v.isEmpty ? "Not known yet" : v }

    /// The same words as the Mac's settings.
    private var connection: String { connLine(state: store.conn) }
}

/// Versions: this app, the host and its hoocode.
private struct AboutPage: View {
    @Environment(Store.self) private var store

    var body: some View {
        List {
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
    @State private var adding: NewItem?
    @State private var name = ""
    @State private var renaming: GroupEdit?
    @State private var emojiFor: EmojiTarget?

    var body: some View {
        let groups = store.groupEdits
        List {
            Section {
                Button("＋ New group") { adding = .group }
                    .accessibilityIdentifier("settings.newgroup")
            }
            ForEach(groups.filter { !$0.archived }, id: \.id) { group in
                let channels = store.groups.first { $0.id == group.id }?.channels ?? []
                Section {
                    ForEach(channels, id: \.id) { channel in
                        NavigationLink(value: Route.channelSettings(channel.id)) {
                            HStack(spacing: 10) {
                                Text(channel.emoji)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(channel.name)
                                    Text(channel.folder)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                }
                            }
                        }
                        .accessibilityIdentifier("settings.channel:\(channel.id)")
                    }
                    Button("＋ New channel") { adding = .channel(groupId: group.id) }
                } header: {
                    HStack {
                        Text(groupLabel(emoji: group.emoji, name: group.name))
                        Spacer()
                        Menu {
                            RowMenuItems(key: "group:\(group.id)") { entry in
                                switch entry.action {
                                case .rename: name = group.name; renaming = group
                                case .changeEmoji:
                                    emojiFor = EmojiTarget(key: "group:\(group.id)", current: group.emoji)
                                case .newChannel: adding = .channel(groupId: group.id)
                                default: break
                                }
                            }
                        } label: {
                            Image(systemName: "ellipsis.circle")
                        }
                        .accessibilityLabel("Group actions")
                        .accessibilityIdentifier("settings.group:\(group.id)")
                    }
                } footer: {
                    if channels.isEmpty { Text("No channels. A group with none can be removed.") }
                }
            }
            let archivedGroups = groups.filter(\.archived)
            let archivedChannels = store.archivedChannels
            if !archivedGroups.isEmpty || !archivedChannels.isEmpty {
                Section("Archived") {
                    ForEach(archivedGroups, id: \.id) { group in
                        HStack {
                            Text(groupLabel(emoji: group.emoji, name: group.name))
                            Text("Group").font(.caption).foregroundStyle(.secondary)
                            Spacer()
                            Button("Restore") {
                                var g = group
                                g.archived = false
                                store.save(g)
                            }
                        }
                    }
                    ForEach(archivedChannels, id: \.id) { channel in
                        let groupLive = groups.first { $0.id == channel.groupId }.map { !$0.archived } ?? true
                        HStack {
                            Text(channelLabel(emoji: channel.emoji, name: channel.name))
                            Spacer()
                            if groupLive {
                                Button("Restore") {
                                    var c = channel
                                    c.archived = false
                                    store.save(c)
                                }
                                .accessibilityIdentifier("settings.restore:\(channel.id)")
                            } else {
                                Text("Restore its group first").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
        }
        .sheet(item: $adding) { NewItemSheet(item: $0) }
        .sheet(item: $emojiFor) { EmojiSheet(key: $0.key, current: $0.current) }
        .alert("Rename group", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $name)
            Button("Save") {
                if var g = renaming {
                    g.name = name
                    store.save(g)
                }
                renaming = nil
            }
            Button("Cancel", role: .cancel) { renaming = nil }
        }
    }

}

/// Settings kept on this phone only.
private struct AppearancePage: View {
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var store = store
        List {
            Section {
                Picker("Theme", selection: $store.theme) {
                    ForEach(["System", "Light", "Dark"], id: \.self) { Text($0) }
                }
                .accessibilityIdentifier("settings.theme")
                Toggle(isOn: $store.useEmoji) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Use emoji for states")
                        Text("Off: coloured dots.").font(.caption).foregroundStyle(.secondary)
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
        List {
            if let settings = draft {
                switch sectionId {
                case "agents": agents(settings)
                case "approvals": approvals(settings)
                default: notifications(settings)
                }
            } else {
                Text("Waiting for your laptop's settings.").foregroundStyle(.secondary)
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
            // The title and its help on the left, the menu on the right, as Default model.
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Show")
                    Text("Final answer: each turn's last words, no code or commands.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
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
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Picker("Close idle sessions after", selection: bind(\.idleMinutes)) {
                    ForEach(idleChoices(), id: \.minutes) { c in Text(c.label).tag(c.minutes) }
                }
                .labelsHidden()
                .pickerStyle(.menu)
            }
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
            Text("Always ask before")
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
            Text("Phone alerts through ntfy")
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
            if let help { Text(help).font(.caption).foregroundStyle(.secondary) }
        }
    }
}

/// One channel's settings: name, emoji, description, group, folder, standing instructions,
/// model, the line that opens its agent in hoocode, and archiving it.
struct ChannelSettingsScreen: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let channelId: String
    @State private var name = ""
    @State private var about = ""
    @State private var archiving = false
    @State private var copied = false

    var body: some View {
        let edit = store.channelEdit(channelId)
        List {
            if let edit, !edit.archived {
                Section {
                    LabeledContent("Name") {
                        TextField("Name", text: $name)
                            .multilineTextAlignment(.trailing)
                            .onSubmit {
                                var e = edit
                                e.name = name
                                store.save(e)
                            }
                            .accessibilityIdentifier("channelsettings.name")
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Description")
                        TextField("What this channel is for", text: $about)
                            .multilineTextAlignment(.leading)
                            .onSubmit {
                                guard var e = store.channelEdit(channelId) else { return }
                                e.description = about
                                store.save(e)
                            }
                            .accessibilityIdentifier("channelsettings.description")
                        Text("Shown under the channel name. Press Return to save.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Picker("Emoji", selection: binding(edit, \.emoji)) {
                        Text("📁 None").tag("")
                        ForEach(emojiGrid(), id: \.self) { Text($0).tag($0) }
                    }
                    Picker("Group", selection: binding(edit, \.groupId)) {
                        ForEach(store.groupEdits.filter { !$0.archived }, id: \.id) { g in
                            Text(groupLabel(emoji: g.emoji, name: g.name)).tag(g.id)
                        }
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Folder")
                        Text(edit.folder)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .textSelection(.enabled)
                    }
                    NavigationLink(value: Route.instructions(channelId)) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Standing instructions")
                            Text(instructionsLine)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(2)
                        }
                    }
                    .accessibilityIdentifier("channelsettings.instructions")
                }
                if let command = store.channel(channelId)?.sessionCommand {
                    Section {
                        HStack(spacing: 8) {
                            Text(command)
                                .font(.caption.monospaced())
                                .foregroundStyle(.secondary)
                                .textSelection(.enabled)
                            Spacer()
                            Button(copied ? "Copied" : "Copy") {
                                UIPasteboard.general.string = command
                                copied = true
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .accessibilityIdentifier("channelsettings.copysession")
                        }
                    } header: {
                        Text("Open in hoocode")
                    } footer: {
                        Text("For people who use hoocode in a terminal.")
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
                Section {
                    Button("Archive channel", role: .destructive) { archiving = true }
                        .accessibilityIdentifier("channelsettings.archive")
                } footer: {
                    Text("Archive keeps the folder and history. Restore it from Settings › Channels.")
                }
            } else {
                Text("This channel is archived. Restore it from Settings › Channels.")
                    .foregroundStyle(.secondary)
            }
        }
        .navigationTitle(edit.map { channelLabel(emoji: $0.emoji, name: $0.name) } ?? "Channel")
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("channelsettings")
        .onAppear {
            name = edit?.name ?? ""
            about = edit?.description ?? ""
            store.readInstructions(channelId)
        }
        .confirmationDialog("Archive this channel?", isPresented: $archiving, titleVisibility: .visible) {
            Button("Archive channel", role: .destructive) {
                guard var e = store.channelEdit(channelId) else { return }
                e.archived = true
                if store.save(e) { dismiss() }
            }
        } message: {
            Text("Its folder, tasks and history are kept. Your laptop refuses this while a task runs.")
        }
    }

    private var instructionsLine: String {
        guard let current = store.instructions[channelId] else { return "AGENTS.md in the folder" }
        let text = current.text.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? "None" : text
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

/// A channel's AGENTS.md: every task in the channel reads it.
struct InstructionsScreen: View {
    @Environment(Store.self) private var store
    let channelId: String
    @State private var text = ""
    @State private var loaded = false
    @State private var saved = false

    var body: some View {
        let current = store.instructions[channelId]
        VStack(alignment: .leading, spacing: 8) {
            if let current {
                Text(current.path)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            TextEditor(text: $text)
                .font(.body.monospaced())
                .scrollContentBackground(.hidden)
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color(.secondarySystemBackground)))
                .accessibilityIdentifier("instructions.text")
            Text(saved ? "Saved." : "Every task in this channel reads these.")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
        .padding()
        .navigationTitle("Standing instructions")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Save") { saved = store.writeInstructions(channelId, text: text) }
                    .disabled(!loaded)
                    .accessibilityIdentifier("instructions.save")
            }
        }
        .onAppear {
            store.readInstructions(channelId)
            if let current {
                text = current.text
                loaded = true
            }
        }
        .onChange(of: current) { _, new in
            if !loaded, let new {
                text = new.text
                loaded = true
            }
        }
        .onChange(of: text) { _, _ in saved = false }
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
