
extension HoomateWalkTests {
    /// The iPhone app on the live model, as a person uses it.
    func testLive() {
        continueAfterFailure = true
        let app = launch(theme: "light")
        func say(_ words: String) {
            type(app, words)
            app.buttons["box.send"].tap()
            hideKeyboard(app)
        }
        /// Says yes to what asks, until nothing works or waits.
        func settle(_ name: String, _ seconds: Double) {
            let end = Date(timeIntervalSinceNow: seconds)
            var quiet = 0
            var asked = 0
            while Date() < end, quiet < 5 {
                let yes = app.buttons["Approve"].firstMatch
                if yes.exists {
                    asked += 1
                    shot(app, "\(name)-asks-\(asked)")
                    if yes.isHittable { yes.tap() } else { app.swipeUp() }
                    sleep(2)
                    continue
                }
                let now = app.buttons["bar.now"].label
                print("LIVE \(name): \(now)")
                quiet = now.contains("No agent") ? quiet + 1 : 0
                if now.contains("for you") { app.swipeUp() }
                sleep(2)
            }
        }
        go(app, "Chat")
        say("What should I check before a long bike ride? Two sentences.")
        sleep(20)
        shot(app, "L01-chat-answer")
        app.buttons["bar.back"].tap()
        go(app, "Channels")
        expect(row(app, "channel", "General"), "General")
        row(app, "channel", "General").tap()
        say("Write a one page packing list for a weekend in the hills, as a document.")
        sleep(10)
        shot(app, "L02-list-started")
        settle("L03-list", 240)
        shot(app, "L04-list-done")
        say("Start a task: use two helpers in the background, and let each of them use a helper of its own, which uses one more. Each writes 1500 words about one bird. Then tell me the birds' names. No files.")
        let card = any(app, "task.card")
        for _ in 1...40 {
            let now = app.buttons["bar.now"].label
            if now.contains("working") { break }
            sleep(1)
        }
        sleep(6)
        shot(app, "L05-helpers-feed")
        let open = app.buttons.matching(identifier: "task.open").allElementsBoundByIndex.last ?? card
        if open.exists, open.isHittable { open.tap() }
        sleep(2)
        shot(app, "L06-helpers-task")
        if any(app, "task.stop").exists {
            any(app, "task.stop").tap()
            sleep(4)
        }
        shot(app, "L07-helpers-stopped")
        app.buttons["bar.back"].tap()
        say("Draw a small owl on a branch at night, as a picture.")
        sleep(12)
        settle("L08-owl", 240)
        shot(app, "L09-owl-done")
        say("Search the web for the newest stable version of the Rust language and tell me it, with the page you read.")
        sleep(10)
        settle("L10-web", 180)
        shot(app, "L11-web-done")
        let last = app.buttons.matching(identifier: "task.open").allElementsBoundByIndex.last
        if let last, last.exists, last.isHittable { last.tap() } else { app.buttons.matching(NSPredicate(format: "label CONTAINS 'Rust'")).allElementsBoundByIndex.last?.tap() }
        sleep(2)
        shot(app, "L11b-web-answer")
        app.buttons["bar.back"].tap()
        app.buttons["bar.back"].tap()
        go(app, "Home")
        sleep(2)
        shot(app, "L12-home-end")
    }
}
