import HoomateCore
import SwiftUI

/// One page in Settings: the Mac's five sections and the phone's Workstation page.
struct SettingsSection: Identifiable {
    let id: String
    let emoji: String
    let name: String

    static let all = [
        SettingsSection(id: "workstation", emoji: "🖥️", name: "Workstation"),
        SettingsSection(id: "channels", emoji: "🗂️", name: "Channels"),
        SettingsSection(id: "agents", emoji: "🤖", name: "Agents"),
        SettingsSection(id: "approvals", emoji: "🛡️", name: "Approvals"),
        SettingsSection(id: "notifications", emoji: "🔔", name: "Notifications"),
        SettingsSection(id: "appearance", emoji: "🎨", name: "Appearance"),
    ]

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
                InfoRow(label: "This app", value: "hoomate-ios \(Store.version)")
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

    private var connection: String {
        switch store.conn {
        case .connecting: "Connecting…"
        case .connected: "Connected"
        case .offline(let reason): "Offline: \(reason)"
        case .refused(let reason): "Refused: \(reason)"
        }
    }
}

/// Every group with its channels. A channel opens its settings page.
private struct ChannelsPage: View {
    @Environment(Store.self) private var store

    var body: some View {
        List {
            ForEach(store.groups, id: \.id) { group in
                Section {
                    if group.channels.isEmpty {
                        Text("No channels").foregroundStyle(.secondary)
                    }
                    ForEach(group.channels, id: \.id) { channel in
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
                } header: {
                    Text("\(group.emoji) \(group.name)")
                }
            }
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

/// Agents, Approvals and Notifications: the host's own settings, shared with the Mac.
private struct HostSettingsPage: View {
    let sectionId: String

    var body: some View {
        List {
            Section {
                Text("These settings live on your laptop's host and are shared with the Mac.")
                    .foregroundStyle(.secondary)
            }
        }
    }
}

/// One channel's settings: what it is called, where its folder is, and archiving it.
struct ChannelSettingsScreen: View {
    @Environment(Store.self) private var store
    let channelId: String

    var body: some View {
        let channel = store.channel(channelId)
        List {
            if let channel {
                Section {
                    InfoRow(label: "Name", value: channel.name)
                    InfoRow(label: "Emoji", value: channel.emoji)
                    if let group = store.groups.first(where: { $0.id == channel.groupId }) {
                        InfoRow(label: "Group", value: "\(group.emoji) \(group.name)")
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Folder")
                        Text(channel.folder)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                    if !channel.description.isEmpty {
                        InfoRow(label: "Description", value: channel.description)
                    }
                }
            } else {
                Text("This channel is archived.").foregroundStyle(.secondary)
            }
        }
        .navigationTitle(channel.map { "\($0.emoji) \($0.name)" } ?? "Channel")
        .navigationBarTitleDisplayMode(.inline)
        .accessibilityIdentifier("channelsettings")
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
