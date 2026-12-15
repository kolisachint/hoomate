import HoomateCore
import SwiftUI

/// What Edit's and Settings › Channels' New buttons make.
enum NewItem: Identifiable, Equatable {
    case group
    case channel(groupId: String)

    var id: String {
        switch self {
        case .group: "group"
        case .channel(let g): "channel:\(g)"
        }
    }
}

/// New group or New channel, as the prototype's sheet draws it: a name, an emoji from the grid
/// and, for a channel, an optional description and its group. The laptop makes the channel's
/// folder.
struct NewItemSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let item: NewItem
    @State private var name = ""
    @State private var emoji = ""
    @State private var groupId = ""
    /// The channel's one line under its name; may stay empty.
    @State private var about = ""

    private var isGroup: Bool { item == .group }

    var body: some View {
        NavigationStack {
            Form {
                Section("Name") {
                    TextField(isGroup ? "e.g. Side projects" : "e.g. Holiday plans", text: $name)
                        .accessibilityIdentifier("new.name")
                }
                Section("Emoji") {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 8), spacing: 8) {
                        ForEach(Array(emojiGrid().prefix(16)), id: \.self) { e in
                            Button { emoji = emoji == e ? "" : e } label: {
                                Text(e)
                                    .font(.title2)
                                    .frame(width: 36, height: 36)
                                    .background(
                                        RoundedRectangle(cornerRadius: 8)
                                            .fill(e == emoji ? Palette.accent.opacity(0.2) : .clear)
                                    )
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("new.emoji:\(e)")
                            .accessibilityAddTraits(e == emoji ? .isSelected : [])
                        }
                    }
                }
                if !isGroup {
                    Section {
                        TextField("e.g. Beds, seeds and the watering plan", text: $about)
                            .accessibilityIdentifier("new.description")
                    } header: {
                        Text("Description (optional)")
                    } footer: {
                        Text("Shown under the channel name.")
                    }
                    Section {
                        Picker("Group", selection: $groupId) {
                            ForEach(store.groupEdits.filter { !$0.archived }, id: \.id) { g in
                                Text("\(g.emoji.isEmpty ? "🗂️" : g.emoji) \(g.name)").tag(g.id)
                            }
                        }
                    } footer: {
                        Text("It gets its own folder on your laptop.")
                    }
                }
            }
            .navigationTitle(isGroup ? "New group" : "New channel")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create", action: create)
                        .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                        .accessibilityIdentifier("new.create")
                }
            }
        }
        .onAppear {
            if case .channel(let g) = item { groupId = g }
        }
    }

    private func create() {
        let sent = isGroup
            ? store.addGroup(name: name, emoji: emoji)
            : store.addChannel(group: groupId, name: name, emoji: emoji, description: about)
        if sent { dismiss() }
    }
}
