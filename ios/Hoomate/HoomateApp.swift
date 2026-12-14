import SwiftUI

@main
struct HoomateApp: App {
    @State private var store = Store()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                .preferredColorScheme(store.scheme)
                .tint(Palette.accent)
        }
    }
}
