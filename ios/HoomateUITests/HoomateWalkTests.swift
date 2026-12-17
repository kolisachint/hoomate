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
        shot(app, "01-workspace-dark")
        openFirstWaitingTask(app)
        shot(app, "03-task-ask-dark")
    }

    func test2WalkLight() {
        let app = launch(theme: "light")

        // 01 The workspace: 🙋 Needs you first, 🏠 Home, then the groups with their channels.
        expect(app.buttons["row.home"], "Home row")
        expect(needsRow(app), "an ask in Needs you")
        expect(channelRow(app, "Garden plan"), "the Garden plan channel")
        shot(app, "01-workspace-light")

        // 01b Edit: ⋯ menus on groups and channels, and New group.
        app.buttons["nav.edit"].tap()
        scrollTo(app, app.buttons["edit.newgroup"])
        expect(app.buttons["edit.newgroup"], "New group in Edit")
        shot(app, "01b-workspace-edit-light")

        // 01c New group: a name, an emoji from the grid, and Create; the laptop adds it.
        app.buttons["edit.newgroup"].tap()
        let newName = app.textFields["new.name"]
        expect(newName, "the new group's name field")
        newName.tap()
        newName.typeText("Side projects")
        app.buttons["new.emoji:💡"].firstMatch.tap()
        shot(app, "01c-new-group-light")
        app.buttons["new.create"].tap()
        expect(
            app.buttons.matching(NSPredicate(format: "label == %@", "Side projects")).firstMatch,
            "the new group on the workspace", timeout: 10)
        app.buttons["nav.edit"].tap()
        for _ in 0..<3 { app.swipeDown() }

        // 02 Home: its own feed, with every channel's asks and results.
        app.buttons["row.home"].tap()
        expect(app.descendants(matching: .any)["composer.field"].firstMatch, "Home's composer")
        shot(app, "02-home-light")
        back(app)

        // 03 The task with its question and answer buttons.
        openFirstWaitingTask(app)
        shot(app, "03-task-ask-light")

        // 04 Approve: the worker finishes, the task is Done with its result, and Close closes it.
        app.buttons["Approve"].firstMatch.tap()
        expect(app.buttons["task.close"], "the Done card's Close", timeout: 20)
        shot(app, "04-task-done-light")

        // 04b The file the worker made shows as a chip on its words; it opens in the reader.
        let fileChip = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH 'document.chip.'")).firstMatch
        expect(fileChip, "the made file's chip on the worker's words")
        fileChip.tap()
        expect(app.descendants(matching: .any)["document.text"].firstMatch, "the file in the reader")
        shot(app, "04b-task-file-light")
        back(app)
        expect(app.buttons["task.close"], "the Done card's Close")
        app.buttons["task.close"].tap()
        expect(app.buttons["task.reopen"], "the Closed card's Reopen")

        // 05 Back to the channel: the agent's feed with its items, settled in place.
        back(app)
        let field = app.descendants(matching: .any)["composer.field"].firstMatch
        expect(field, "the channel's composer")
        shot(app, "05-channel-light")

        // 06 Start a task with the ＋ menu's "Who decides".
        app.buttons["composer.plus"].tap()
        let start = app.buttons["Start a task"]
        expect(start, "the Start a task choice")
        start.tap()
        expect(app.staticTexts["composer.mode"], "the composer's mode line")
        field.tap()
        field.typeText("Order tomato seeds from the shop")
        app.buttons["composer.send"].tap()
        expect(app.staticTexts["Order tomato seeds from the shop"].firstMatch, "the asked line")
        shot(app, "06-asked-light")

        // 07 The Active tray above the composer opens a live task.
        let chip = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tray.'")).firstMatch
        expect(chip, "a task in the Active tray", timeout: 20)
        shot(app, "07-tray-light")

        // 08 Back to the workspace, and 📎 Files: every file sent and made, with where it came from.
        back(app)
        expect(app.buttons["row.home"], "Home row")
        let filesRow = app.descendants(matching: .any)["row.files"].firstMatch
        scrollTo(app, filesRow)
        filesRow.tap()
        let fileRow = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH 'files.row.'")).firstMatch
        expect(fileRow, "a file in Files")
        shot(app, "07b-files-light")
        fileRow.tap()
        expect(app.descendants(matching: .any)["document.text"].firstMatch, "the file in the reader")
        shot(app, "07c-file-open-light")
        back(app)
        back(app)
        for _ in 0..<3 { app.swipeDown() }

        // The search palette.
        expect(app.buttons["row.home"], "Home row")
        app.buttons["nav.search"].tap()
        expect(app.descendants(matching: .any)["palette.sheet"].firstMatch, "the palette")
        shot(app, "08-palette-light")

        // 09 Type to find a channel, and open it.
        let search = app.searchFields.firstMatch
        expect(search, "the search field")
        search.tap()
        search.typeText("gard")
        let found = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'palette.' AND label BEGINSWITH 'Garden plan'")
        ).firstMatch
        // A slow simulator can take 30 s to settle after typing or a screen change.
        expect(found, "the Garden plan channel in the palette", timeout: 30)
        shot(app, "09-palette-found-light")
        found.tap()
        expect(app.descendants(matching: .any)["composer.field"].firstMatch, "the channel's composer", timeout: 30)

        // 10 Settings, from the workspace's ⚙️.
        back(app)
        app.buttons["nav.settings"].tap()
        expect(app.buttons["settings.workstation"], "the Workstation section")
        shot(app, "10-settings-light")

        // 11 Agents: the laptop's own settings, shared with the Mac.
        app.buttons["settings.agents"].tap()
        expect(app.descendants(matching: .any)["settings.autostart"].firstMatch, "the Agents page")
        shot(app, "11-settings-agents-light")
        back(app)

        // 12 A channel's settings, from Settings › Channels.
        app.buttons["settings.channels"].tap()
        let garden = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'settings.channel:' AND label CONTAINS 'Garden plan'")
        ).firstMatch
        expect(garden, "Garden plan under Channels")
        shot(app, "12-settings-channels-light")
        garden.tap()
        expect(app.buttons["channelsettings.archive"], "the channel's Archive button")
        shot(app, "13-channel-settings-light")
    }

    // MARK: Helpers

    private func launch(theme: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["HOOMATE_PAIRING"] = pairing
        app.launchEnvironment["HOOMATE_THEME"] = theme
        app.launch()
        return app
    }

    /// Opens the first task in 🙋 Needs you.
    private func openFirstWaitingTask(_ app: XCUIApplication) {
        let row = needsRow(app)
        expect(row, "a waiting task")
        row.tap()
        expect(app.descendants(matching: .any)["task.ask"].firstMatch, "the task's question")
    }

    private func needsRow(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'needs.task:'")).firstMatch
    }

    private func channelRow(_ app: XCUIApplication, _ name: String) -> XCUIElement {
        app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'row.channel:' AND label CONTAINS %@", name)
        ).firstMatch
    }

    /// The navigation bar's Back button.
    private func back(_ app: XCUIApplication) {
        app.navigationBars.buttons.element(boundBy: 0).tap()
    }

    /// Swipes up until a row the List has not built yet exists, at most six times.
    private func scrollTo(_ app: XCUIApplication, _ element: XCUIElement) {
        var tries = 0
        while !element.waitForExistence(timeout: 1) && tries < 6 {
            app.swipeUp()
            tries += 1
        }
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
