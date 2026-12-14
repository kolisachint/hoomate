import XCTest

/// A walk through every screen against a real host: `scripts/demo-host.sh` starts
/// `hoomate host --demo` with seeded channels and asks, and its pairing line reaches this runner as
/// HOOMATE_PAIRING (xcodebuild passes TEST_RUNNER_HOOMATE_PAIRING through). Each step asserts what
/// it relies on and attaches a screenshot named `NN-screen-light` or `NN-screen-dark`.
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
        expect(app.textFields["pair.field"], "the pairing field")
        shot(app, "00-pairing-light")
    }

    /// Dark, looking only (the light walk answers the asks).
    func test1LookDark() {
        let app = launch(theme: "dark")
        expect(app.buttons["row.home"], "Home row")
        shot(app, "01-tree-dark")
        openFirstWaitingTask(app)
        shot(app, "03-task-ask-dark")
    }

    func test2WalkLight() {
        let app = launch(theme: "light")

        // 01 The tree: Home, the groups and their channels, with the needs-you counts.
        expect(app.buttons["row.home"], "Home row")
        expect(app.staticTexts["PERSONAL"], "Personal group")
        shot(app, "01-tree-light")

        // 02 Needs you: every task that waits on the person.
        app.segmentedControls["tree.filter"].buttons.element(boundBy: 1).tap()
        expect(taskRow(app), "a waiting task")
        shot(app, "02-needs-you-light")

        // 03 The task with its question and answer buttons.
        openFirstWaitingTask(app)
        shot(app, "03-task-ask-light")

        // 04 Approve: the worker finishes, the task is Done with its result, and Close folds it away.
        app.buttons["Approve"].tap()
        expect(app.staticTexts["Done"], "the task is done", timeout: 20)
        shot(app, "04-task-done-light")
        app.buttons["Task actions"].tap()
        expect(app.buttons["Close"], "the Close action")
        app.buttons["Close"].tap()
        expect(app.staticTexts["Closed"], "the task is closed")

        // 05 A channel's feed with its task cards.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.segmentedControls["tree.filter"].buttons.element(boundBy: 0).tap()
        let channel = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden plan'")).firstMatch
        expect(channel, "the Garden plan channel")
        channel.tap()
        let field = app.descendants(matching: .any)["composer.field"].firstMatch
        expect(field, "the composer")
        shot(app, "05-channel-light")

        // 06 Ask in the channel: a new task starts.
        field.tap()
        field.typeText("Order tomato seeds from the shop")
        app.buttons["composer.send"].tap()
        expect(app.staticTexts["Order tomato seeds from the shop"].firstMatch, "the asked line")
        shot(app, "06-asked-light")

        // 07 The channel's tasks, in the right panel.
        app.buttons["channel.tasks"].tap()
        expect(app.buttons.matching(NSPredicate(format: "label CONTAINS 'tomato'")).firstMatch, "the new task")
        shot(app, "07-channel-tasks-light")

        // 08 The left button goes back to the tree.
        app.buttons["Done"].tap()
        app.buttons["nav.tree"].tap()
        expect(app.buttons["row.home"], "Home row")

        // 09 The search palette: what needs you, the open tasks and the channels.
        app.buttons["nav.search"].tap()
        expect(app.descendants(matching: .any)["palette.sheet"].firstMatch, "the palette")
        shot(app, "09-palette-light")

        // 10 Type to find a channel, and open it.
        let search = app.searchFields.firstMatch
        expect(search, "the search field")
        search.tap()
        search.typeText("gard")
        let found = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'palette.' AND label BEGINSWITH 'Garden plan'")
        ).firstMatch
        expect(found, "the Garden plan channel in the palette")
        shot(app, "10-palette-found-light")
        found.tap()
        expect(app.descendants(matching: .any)["composer.field"].firstMatch, "the channel's composer")
    }

    // MARK: Helpers

    private func launch(theme: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["HOOMATE_PAIRING"] = pairing
        app.launchEnvironment["HOOMATE_THEME"] = theme
        app.launch()
        return app
    }

    private func openFirstWaitingTask(_ app: XCUIApplication) {
        app.segmentedControls["tree.filter"].buttons.element(boundBy: 1).tap()
        let row = taskRow(app)
        expect(row, "a waiting task")
        row.tap()
        expect(app.descendants(matching: .any)["task.ask"].firstMatch, "the task's question")
    }

    private func taskRow(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'row.task:'")).firstMatch
    }

    private func expect(
        _ element: XCUIElement, _ what: String, timeout: TimeInterval = 10,
        file: StaticString = #filePath, line: UInt = #line
    ) {
        XCTAssertTrue(element.waitForExistence(timeout: timeout), "missing: \(what)", file: file, line: line)
    }

    private func shot(_ app: XCUIApplication, _ name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
