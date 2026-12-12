import HoomateCore
import SwiftUI

/// Everything the navigation stack can push: the iPhone drills down tree -> channel -> task.
enum Route: Hashable {
    case channel(String)
    case task(String)
}

struct RootView: View {
    @Environment(Store.self) private var store
    @State private var path: [Route] = []

    var body: some View {
        @Bindable var store = store
        Group {
            if store.paired {
                NavigationStack(path: $path) {
                    TreeScreen(path: $path)
                        .navigationDestination(for: Route.self) { route in
                            switch route {
                            case .channel(let id): ChannelScreen(channelId: id, path: $path)
                            case .task(let id): TaskScreen(taskId: id, path: $path)
                            }
                        }
                }
            } else {
                PairingView()
            }
        }
        .alert(
            "hoomate",
            isPresented: Binding(
                get: { store.notice != nil }, set: { if !$0 { store.notice = nil } }),
            actions: { Button("OK") { store.notice = nil } },
            message: { Text(store.notice ?? "") }
        )
    }
}

/// One line on how the connection stands, shown when it is not connected.
struct ConnectionBanner: View {
    @Environment(Store.self) private var store

    var body: some View {
        switch store.conn {
        case .connected:
            EmptyView()
        case .connecting:
            banner("Connecting to your laptop…", color: .secondary)
        case .offline(let reason):
            banner("Offline: \(reason). Trying again.", color: Palette.needsYou)
        case .refused(let reason):
            HStack {
                Text("The host said no: \(reason)")
                Spacer()
                Button("Pair again") { store.unpair() }
                    .buttonStyle(.borderedProminent)
            }
            .font(.footnote)
            .padding(12)
            .background(Palette.stopped.opacity(0.12))
        }
    }

    private func banner(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(color)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(.bar)
            .accessibilityIdentifier("connection.banner")
    }
}

/// The left-panel button: back to the tree from any depth, as Inkuno's sidebar button.
struct TreeButton: View {
    @Binding var path: [Route]

    var body: some View {
        Button { path.removeAll() } label: { Image(systemName: "sidebar.leading") }
            .accessibilityLabel("All channels")
            .accessibilityIdentifier("nav.tree")
    }
}
