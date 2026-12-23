import InkunoMarkdown
import SwiftUI

@main
struct HoomateApp: App {
    @State private var store = Store()
    @State private var nav = Nav()

    init() {
        // Before any document is drawn: Inkuno's core builds its font database once, and the
        // simulator has no readable system fonts, so figures would draw blank labels.
        FigureFonts.registerOnce()
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                .environment(nav)
                .preferredColorScheme(store.scheme)
                .tint(Palette.accent)
        }
    }
}
