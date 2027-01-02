import XCTest

/// A walk through every screen against a real host: `scripts/demo-host.sh` starts
/// `hoomate host --demo` with seeded channels, chats, artefacts and asks, and its pairing line
/// reaches this runner as HOOMATE_PAIRING (xcodebuild passes TEST_RUNNER_HOOMATE_PAIRING through).
/// Each step asserts what it relies on and attaches a screenshot named `NN-screen-light` or
/// `NN-screen-dark`.
final class HoomateWalkTests: XCTestCase {
    private var pairing: String {
        ProcessInfo.processInfo.environment["HOOMATE_PAIRING"] ?? ""
    }

    override func setUpWithError() throws {
        continueAfterFailure = false
        try XCTSkipIf(pairing.isEmpty, "no host: run scripts/demo-host.sh and pass its line")
    }

    /// Unpaired, the app opens on the pairing screen.
    func test0Pairing() {
        let app = XCUIApplication()
        app.launchEnvironment["HOOMATE_THEME"] = "light"
        app.launch()
        expect(any(app, "pair.field"), "the pairing field")
        shot(app, "00-pairing-light")
    }

    /// Dark, looking only (the light walk answers the asks).
    func test1LookDark() {
        let app = launch(theme: "dark")
        expect(any(app, "turn.card"), "what waits on Home")
        shot(app, "01-home-dark")
        app.buttons["turn.open"].firstMatch.tap()
        expect(any(app, "task.state"), "the task's state")
        shot(app, "02-task-dark")
        app.buttons["bar.back"].tap()
        go(app, "Channels")
        expect(row(app, "channel", "Garden plan"), "the Garden plan channel")
        shot(app, "03-channels-dark")
        row(app, "channel", "Garden plan").tap()
        expect(any(app, "box.field"), "the channel's box")
        shot(app, "04-channel-dark")
        app.buttons["bar.now"].tap()
        expect(any(app, "now.sheet"), "Now")
        shot(app, "05-now-dark")
    }

    func test2Places() {
        let app = launch(theme: "light")

        // Home: what waits first, with its answers.
        expect(any(app, "turn.card"), "what waits on Home")
        XCTAssertTrue(app.buttons["bar.now"].label.contains("for you"), "VoiceOver hears what waits")
        shot(app, "10-home-light")

        // The task it belongs to; approving it there brings its result.
        app.buttons["turn.open"].firstMatch.tap()
        expect(any(app, "task.state"), "the task's state")
        shot(app, "11-task-asks-light")
        app.buttons["Approve"].firstMatch.tap()
        expect(any(app, "task.result"), "the task's result", timeout: 40)
        app.buttons["task.steps"].tap()
        shot(app, "12-task-done-light")

        // A swipe from the edge goes back, with no bar at the top.
        swipeBack(app)
        expect(app.buttons["place.Home"], "the four places after a swipe back")
        shot(app, "13-home-answered-light")

        // Chat: the chats, and a new one from the box.
        go(app, "Chat")
        expect(rows(app, "chat").firstMatch, "a chat")
        shot(app, "14-chat-light")
        type(app, "Which herbs like shade?")
        app.buttons["box.send"].tap()
        expect(app.staticTexts["Which herbs like shade?"].firstMatch, "the words in the new chat")
        expect(app.buttons["channel.context"], "the chat's context line")
        hideKeyboard(app)
        shot(app, "15-chat-open-light")

        // Its context: start fresh, and Undo.
        app.buttons["channel.context"].tap()
        expect(app.buttons["context.fresh"], "Start fresh")
        shot(app, "16-context-light")
        app.buttons["bar.back"].tap()

        // A longer chat: the bar and the box make room for older words, and come back at the newest.
        let more = String(repeating: "Tell me more about herbs that grow well in a small shady bed. ", count: 5)
        for _ in 1...3 {
            type(app, more)
            app.buttons["box.send"].tap()
            hideKeyboard(app)
        }
        app.swipeDown(velocity: .slow)
        expectBar(app, away: true, "the bar while older words are read")
        shot(app, "17-chat-older-light")
        app.swipeUp()
        app.swipeUp()
        expectBar(app, away: false, "the bar at the newest words")
        expect(any(app, "box.field"), "the box at the newest words")
        shot(app, "18-chat-newest-light")

        // The bar leads to the top of Chat.
        app.buttons["bar.place"].tap()
        expect(rows(app, "chat").firstMatch, "the chats again")
    }

    func test3Channels() {
        let app = launch(theme: "light")
        go(app, "Channels")
        expect(row(app, "channel", "Garden plan"), "the Garden plan channel")
        shot(app, "20-channels-light")

        // Edit: every row has its menu, and can be dragged.
        app.buttons["channels.edit"].tap()
        expect(any(app, "arrange.Garden plan"), "Garden plan while arranging")
        shot(app, "21-channels-edit-light")
        app.buttons["channels.edit"].tap()

        // A new channel opens once the laptop has made it.
        scrollTo(app, app.buttons["new.channel"])
        app.buttons["new.channel"].tap()
        expect(any(app, "new.name"), "the new channel's name")
        any(app, "new.name").tap()
        any(app, "new.name").typeText("Side projects")
        shot(app, "22-new-channel-light")
        app.buttons["form.save"].tap()
        expect(app.buttons["channel.context"], "the new channel, open", timeout: 20)
        XCTAssertTrue(app.buttons["bar.place"].label.hasPrefix("Side projects"))

        // A channel: its feed, and words with a time in them become a schedule.
        app.buttons["bar.place"].tap()
        row(app, "channel", "Garden plan").tap()
        expect(any(app, "task.card"), "a task in the feed")
        shot(app, "23-channel-light")
        type(app, "Every weekday at 7 check the weather for the beds")
        expect(any(app, "box.when"), "the time over the box")
        shot(app, "24-channel-time-light")
        app.buttons["box.send"].tap()
        expect(app.buttons["feed.schedule"].firstMatch, "the schedule in the feed")
        hideKeyboard(app)

        // Words with no time go to the agent.
        type(app, "Order tomato seeds from the shop")
        app.buttons["box.send"].tap()
        expect(app.staticTexts["Order tomato seeds from the shop"].firstMatch, "the asked line")
        hideKeyboard(app)
        shot(app, "25-channel-asked-light")

        // Scheduled, from Home.
        app.buttons["bar.back"].tap()
        go(app, "Home")
        // The agent's question adds a row and moves the ones under it.
        let busy = NSPredicate(format: "identifier == 'bar.now' AND label CONTAINS 'working'")
        expectGone(app.buttons.matching(busy).firstMatch, "the working agent", timeout: 30)
        scrollTo(app, app.buttons["home.scheduled"])
        app.buttons["home.scheduled"].tap()
        expect(rows(app, "", prefix: "schedule.").firstMatch, "the schedule in Scheduled")
        shot(app, "26-scheduled-light")
        rows(app, "", prefix: "schedule.").firstMatch.tap()
        expect(any(app, "schedule.text"), "the schedule's form")
        shot(app, "27-schedule-form-light")
        app.buttons["form.cancel"].tap()
    }

    func test4Document() {
        let app = launch(theme: "light")
        go(app, "Artefacts")
        expect(row(app, "artefact", "planting-calendar.md"), "the planting calendar")
        shot(app, "30-artefacts-light")

        // A document, full screen, and its box.
        row(app, "artefact", "planting-calendar.md").tap()
        expect(any(app, "document.text"), "the document", timeout: 20)
        shot(app, "31-document-light")
        // The bar makes room as the page is read; a tap, or a little way back, brings it.
        // (A quick swipe runs on to the end, where the bar comes back by itself.)
        app.swipeUp(velocity: .slow)
        expectBar(app, away: true, "the bar while the document is read")
        shot(app, "31b-document-room-light")
        app.tap()
        expectBar(app, away: false, "the bar after a tap")
        app.buttons["bar.ask"].tap()
        expect(any(app, "box.field"), "the document's box")
        shot(app, "32-document-ask-light")
        hideKeyboard(app)
    }

    func test5Page() {
        let app = launch(theme: "light")
        go(app, "Artefacts")
        // A table and a page.
        row(app, "artefact", "seed-costs.csv").tap()
        expect(any(app, "document.text"), "the table", timeout: 20)
        shot(app, "33-table-light")
        app.buttons["bar.back"].tap()
        row(app, "artefact", "bed-plan.html").tap()
        expect(any(app, "document.page"), "the page", timeout: 20)
        expect(app.staticTexts["Bed plan"].firstMatch, "the page's own words", timeout: 20)
        // Its script and its style came from the laptop, and it can be pressed.
        expect(app.staticTexts["Tomatoes"].firstMatch, "what the page's script draws", timeout: 20)
        shot(app, "34-page-light")
        app.webViews.buttons["Water the beds"].tap()
        expect(app.staticTexts["Watered, 1 so far"].firstMatch, "the page's button at work")
        // It can ask, and hears the answer.
        app.webViews.buttons["Clear"].tap()
        expect(app.alerts.staticTexts["Start counting again?"], "the page's question")
        app.alerts.buttons["Cancel"].tap()
        expect(app.staticTexts["Watered, 1 so far"].firstMatch, "the count after Cancel")
        app.webViews.buttons["Clear"].tap()
        expect(app.alerts.buttons["OK"], "the page's question again")
        app.alerts.buttons["OK"].tap()
        expect(app.staticTexts["Not watered yet"].firstMatch, "the count after OK")
        app.webViews.buttons["Water the beds"].tap()
        expect(app.staticTexts["Watered, 1 so far"].firstMatch, "the count from the start")
        // A link to another page of the folder, and Back.
        app.webViews.links["Notes on the beds"].tap()
        expect(app.staticTexts["The left bed has more sun."].firstMatch, "the second page", timeout: 20)
        shot(app, "34b-page-second-light")
        app.buttons["bar.back"].tap()
        expect(app.webViews.buttons["Water the beds"], "the first page again", timeout: 20)
        // The outside asks first.
        app.webViews.links["More on raised beds"].tap()
        expect(app.alerts.buttons["Cancel"], "the question before the browser opens")
        shot(app, "34c-page-outside-light")
        app.alerts.buttons["Cancel"].tap()
        // The page fills the screen as it is read.
        app.swipeUp(velocity: .slow)
        expectBar(app, away: true, "the bar while the page is read")
        shot(app, "34d-page-room-light")
        app.swipeDown()
        expectBar(app, away: false, "the bar on the way back up")
        // Its options: Reload, Save a copy and Share.
        app.buttons["bar.options"].tap()
        expect(app.buttons["Save a copy…"], "Save a copy in the page's options")
        expect(app.buttons["Share…"], "Share in the page's options")
        shot(app, "34e-page-options-light")
        app.buttons["Reload"].tap()
        expect(app.staticTexts["Watered, 1 so far"].firstMatch, "what the page kept, after Reload", timeout: 20)
        // A file with a viewer of its own opens in it.
        app.webViews.links["The planting calendar"].tap()
        expect(any(app, "document.text"), "the linked document", timeout: 20)
        app.buttons["bar.back"].tap()
        expect(any(app, "document.page"), "the page again", timeout: 20)
    }

    func test6Picture() {
        let app = launch(theme: "light")
        go(app, "Artefacts")
        // A picture: a tap puts the bar away, the next brings it back.
        row(app, "artefact", "garden.png").tap()
        let picture = any(app, "document.picture")
        expect(picture, "the picture", timeout: 20)
        picture.tap()
        expectBar(app, away: true, "the bar over the picture")
        shot(app, "34f-picture-light")
        picture.tap()
        expectBar(app, away: false, "the bar after a second tap")
        app.buttons["bar.back"].tap()

        // A video plays from the phone's own copy, and it can be shared and saved.
        row(app, "artefact", "spring-walk.mp4").tap()
        expect(any(app, "document.video"), "the video", timeout: 30)
        shot(app, "34g-video-light")
        app.buttons["bar.share"].tap()
        let sheet = app.otherElements["ActivityListView"]
        expect(sheet, "the share sheet", timeout: 30)
        shot(app, "34h-share-light")
        dismiss(app, sheet, "the share sheet")
        app.buttons["bar.back"].tap()

        // One box asks, finds and schedules.
        app.buttons["ask.open"].tap()
        let ask = any(app, "ask.field")
        expect(ask, "the ask box")
        ask.typeText("gard")
        shot(app, "35-ask-light")
        // A slow simulator can take 30 s to settle after typing.
        let found = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'ask.row.' AND label CONTAINS 'Garden plan'")
        ).firstMatch
        expect(found, "Garden plan in the box", timeout: 30)
        found.tap()
        expect(app.buttons["channel.context"], "the channel", timeout: 30)
    }

    func test7Settings() {
        let app = launch(theme: "light")
        expect(app.buttons["home.settings"], "Settings on Home")
        app.buttons["home.settings"].tap()
        expect(app.buttons["settings.agents"], "the Agents section")
        shot(app, "40-settings-light")
        app.buttons["settings.agents"].tap()
        expect(any(app, "settings.autostart"), "the Agents page")
        shot(app, "41-settings-agents-light")
        app.buttons["bar.back"].tap()
        app.buttons["settings.workstation"].tap()
        expect(any(app, "settings.pairagain"), "the Workstation page")
        shot(app, "41b-settings-workstation-light")
        app.buttons["bar.back"].tap()
        // The demo's laptop is reached at this machine's own address, so the phone itself needs nothing.
        app.buttons["settings.permissions"].tap()
        expect(any(app, "settings.needs"), "the Permissions page")
        shot(app, "41c-settings-permissions-light")
        app.buttons["bar.back"].tap()
        app.buttons["settings.channels"].tap()
        let garden = app.buttons["settings.channel.Garden plan"]
        expect(garden, "Garden plan under Channels")
        shot(app, "42-settings-channels-light")
        garden.tap()
        expect(app.buttons["channelsettings.instructions"], "the channel's instructions")
        shot(app, "43-channel-settings-light")
    }

    // MARK: Helpers

    private func launch(theme: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["HOOMATE_PAIRING"] = pairing
        app.launchEnvironment["HOOMATE_THEME"] = theme
        app.launch()
        expect(app.buttons["place.Home"], "the bar", timeout: 30)
        return app
    }

    private func any(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any)[id].firstMatch
    }

    private func rows(_ app: XCUIApplication, _ kind: String, prefix: String? = nil) -> XCUIElementQuery {
        app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@", prefix ?? "row.\(kind)."))
    }

    private func row(_ app: XCUIApplication, _ kind: String, _ name: String) -> XCUIElement {
        app.buttons["row.\(kind).\(name)"].firstMatch
    }

    /// Taps one of the four places.
    private func go(_ app: XCUIApplication, _ place: String) {
        expect(app.buttons["place.\(place)"], "\(place) in the bar")
        app.buttons["place.\(place)"].tap()
    }

    /// Types in the open page's box.
    private func type(_ app: XCUIApplication, _ words: String) {
        let field = any(app, "box.field")
        expect(field, "the box")
        field.tap()
        field.typeText(words)
    }

    private func hideKeyboard(_ app: XCUIApplication) {
        let hide = app.buttons["box.hidekeyboard"]
        if hide.waitForExistence(timeout: 3) { hide.tap() }
        expect(app.buttons["bar.now"], "the bar under the box")
    }

    private func swipeBack(_ app: XCUIApplication) {
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.0, dy: 0.4))
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.4))
        edge.press(forDuration: 0.05, thenDragTo: middle)
    }

    /// Swipes up until something further down can be tapped, at most six times.
    private func scrollTo(_ app: XCUIApplication, _ element: XCUIElement) {
        var tries = 0
        while !(element.waitForExistence(timeout: 1) && element.isHittable), tries < 6 {
            app.swipeUp()
            tries += 1
        }
        // Half under the box at the bottom it counts as hittable, and the tap goes to the box.
        let box = app.buttons["ask.open"]
        settle(element)
        if box.exists, element.exists, element.frame.intersects(box.frame) {
            func at(_ y: CGFloat) -> XCUICoordinate { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: y)) }
            at(0.6).press(forDuration: 0.1, thenDragTo: at(0.45))
            settle(element)
        }
    }

    /// Waits until an element stays where it is: a tap goes to where it was a moment ago.
    private func settle(_ element: XCUIElement) {
        var last = CGRect.null
        for _ in 0..<20 {
            let now = element.frame
            if now == last { return }
            last = now
            usleep(500_000)
        }
    }

    /// Closes one of the system's sheets, whose buttons change with each iOS: a tap beside it, else a
    /// pull down.
    private func dismiss(_ app: XCUIApplication, _ sheet: XCUIElement, _ what: String) {
        func at(_ y: CGFloat) -> XCUICoordinate { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: y)) }
        at(0.12).tap()
        for start in [0.55, 0.65, 0.45] where !sheet.waitForNonExistence(timeout: 3) {
            at(start).press(forDuration: 0.1, thenDragTo: at(0.98))
        }
        expectGone(sheet, what)
    }

    /// The bar has made room, or is back. (It slides out below the screen, and stays in the tree.)
    /// Asked of the bar's middle: 9 times of 40 the simulator called Back not hittable with the bar back
    /// in its place, while a tap there did go back.
    private func expectBar(
        _ app: XCUIApplication, away: Bool, _ what: String, file: StaticString = #filePath, line: UInt = #line
    ) {
        let end = Date(timeIntervalSinceNow: 10)
        let bar = app.buttons["bar.place"]
        while bar.isHittable == away, Date() < end { usleep(200_000) }
        let right = bar.isHittable != away
        if !right { shot(app, "failed: \(what)") }
        XCTAssertTrue(right, "\(away ? "still there" : "missing"): \(what)", file: file, line: line)
    }

    private func expectGone(
        _ element: XCUIElement, _ what: String, timeout: TimeInterval = 10,
        file: StaticString = #filePath, line: UInt = #line
    ) {
        let gone = NSPredicate(format: "exists == false")
        let wait = XCTNSPredicateExpectation(predicate: gone, object: element)
        let done = XCTWaiter.wait(for: [wait], timeout: timeout) == .completed
        if !done { shot(XCUIApplication(), "failed: still there: \(what)") }
        XCTAssertTrue(done, "still there: \(what)", file: file, line: line)
    }

    private func expect(
        _ element: XCUIElement, _ what: String, timeout: TimeInterval = 10,
        file: StaticString = #filePath, line: UInt = #line
    ) {
        let there = element.waitForExistence(timeout: timeout)
        if !there { shot(XCUIApplication(), "failed: missing: \(what)") }
        XCTAssertTrue(there, "missing: \(what)", file: file, line: line)
    }

    private func shot(_ app: XCUIApplication, _ name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        // Where everything is, in the log: the layout can be read without the picture.
        if let page = try? app.snapshot() {
            var lines: [String] = []
            describe(page, &lines)
            print("LAYOUT \(name)\n" + lines.joined(separator: "\n") + "\nEND \(name)")
        }
    }

    private func describe(_ e: XCUIElementSnapshot, _ lines: inout [String]) {
        let kinds: [XCUIElement.ElementType: String] = [
            .button: "button", .staticText: "text", .textField: "field", .textView: "field",
            .switch: "switch", .image: "image", .webView: "web", .navigationBar: "NAVBAR",
            .scrollView: "scroll", .table: "list", .collectionView: "list",
        ]
        if let kind = kinds[e.elementType], kind != "image" || !e.label.isEmpty {
            let f = e.frame
            let words = e.label.isEmpty ? e.identifier : e.label
            lines.append(
                "\(kind) \(Int(f.minX)),\(Int(f.minY)) \(Int(f.width))x\(Int(f.height)) "
                    + String(words.replacingOccurrences(of: "\n", with: " / ").prefix(90)))
        }
        for child in e.children { describe(child, &lines) }
    }
}
