
extension HoomateWalkTests {
    /// The bar after older words, again and again.
    func testBarAgain() {
        continueAfterFailure = true
        let app = launch(theme: "light")
        go(app, "Chat")
        type(app, "Which herbs like shade?")
        app.buttons["box.send"].tap()
        expect(app.buttons["channel.context"], "the chat")
        hideKeyboard(app)
        let more = String(repeating: "Tell me more about herbs that grow well in a small shady bed. ", count: 5)
        for _ in 1...3 { type(app, more); app.buttons["box.send"].tap(); hideKeyboard(app) }
        let back = app.buttons["bar.back"]
        var bad = 0
        for n in 1...40 {
            app.swipeDown(velocity: .slow)
            usleep(UInt32(300_000 + n * 20_000))
            let went = !back.isHittable
            app.swipeUp()
            app.swipeUp()
            let end = Date(timeIntervalSinceNow: 6)
            while !back.isHittable, Date() < end { usleep(200_000) }
            let ok = back.isHittable
            print("BAR \(n) went=\(went) back=\(ok) frame=\(back.frame) box=\(any(app, "box.field").frame)")
            if !ok {
                bad += 1
                for id in ["box.field", "box.send", "bar.place", "bar.now", "bar.back"] {
                    print("BAR   \(id) hittable=\(any(app, id).isHittable) enabled=\(any(app, id).isEnabled)")
                }
                // Would a finger reach it?
                app.coordinate(withNormalizedOffset: .zero).withOffset(
                    CGVector(dx: back.frame.midX, dy: back.frame.midY)).tap()
                sleep(1)
                let left = app.buttons["place.Home"].exists
                print("BAR   a tap on Back leaves the chat: \(left)")
                if left { rows(app, "chat").firstMatch.tap(); sleep(1) }
            }
        }
        print("BAR bad=\(bad) of 40")
    }
}
