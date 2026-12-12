import SwiftUI

@main
struct HoomateApp: App {
    @State private var store = Store()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                .preferredColorScheme(Store.forcedScheme)
                .tint(Palette.accent)
        }
    }
}
