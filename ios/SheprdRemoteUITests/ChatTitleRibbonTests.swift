import XCTest

final class ChatTitleRibbonTests: XCTestCase {
    @MainActor
    func testTitleOpensSessionSettings() {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoChat", "c1", "-hideDemoBar", "YES", "-provisionalAlerts", "YES"]
        app.launch()
        let title = app.buttons["chat-session-title"]
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        title.tap()
        XCTAssertTrue(app.navigationBars["Session"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testFavoriteCanBeToggledFromChatAndSessionSheet() {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoChat", "c1", "-hideDemoBar", "YES", "-provisionalAlerts", "YES"]
        app.launch()

        let ribbonStar = app.buttons["chat-favorite-button"]
        XCTAssertTrue(ribbonStar.waitForExistence(timeout: 10))
        XCTAssertEqual(ribbonStar.label, "Remove from Favorites")

        ribbonStar.tap()
        XCTAssertEqual(ribbonStar.label, "Add to Favorites")

        app.buttons["chat-session-title"].tap()
        XCTAssertTrue(app.navigationBars["Session"].waitForExistence(timeout: 5))

        let sessionStar = app.buttons["session-favorite-button"]
        XCTAssertTrue(sessionStar.waitForExistence(timeout: 5))
        XCTAssertEqual(sessionStar.label, "Add to Favorites")

        sessionStar.tap()
        XCTAssertEqual(sessionStar.label, "Remove from Favorites")
    }

    @MainActor
    func testScrollingUpHidesTopPillsAndScrollingDownShowsThem() {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoChat", "c1", "-hideDemoBar", "YES", "-provisionalAlerts", "YES"]
        app.launch()

        let title = app.buttons["chat-session-title"]
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        let pinnedPrompt = app.buttons["chat-pinned-prompt"]
        XCTAssertTrue(pinnedPrompt.waitForExistence(timeout: 5))

        // Dragging downward scrolls up through the conversation and hides both top pills.
        let scroll = app.tables.firstMatch.exists ? app.tables.firstMatch : app.scrollViews.firstMatch
        XCTAssertTrue(scroll.waitForExistence(timeout: 5))
        scroll.swipeDown()

        let gone = NSPredicate(format: "exists == false")
        expectation(for: gone, evaluatedWith: title)
        expectation(for: gone, evaluatedWith: pinnedPrompt)
        waitForExpectations(timeout: 5)

        // Dragging upward scrolls back down and brings the session ribbon back.
        scroll.swipeUp()
        XCTAssertTrue(title.waitForExistence(timeout: 5))
    }
}

/// A chat named after its latest prompt (the demo's `c5`) says the prompt
/// once, in its title, and shows the rest of it on a tap.
final class PromptTitleRibbonTests: XCTestCase {
    private let goToPrompt = "chat-prompt-reveal"

    @MainActor
    private func launch() -> (app: XCUIApplication, title: XCUIElement) {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoChat", "c5", "-hideDemoBar", "YES", "-provisionalAlerts", "YES"]
        app.launch()
        return (app, app.buttons["chat-prompt-title"])
    }

    @MainActor
    func testTitleOpensThePromptAndGoingToItCloses() {
        let (app, title) = launch()
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        XCTAssertEqual(title.value as? String, "Collapsed")
        XCTAssertFalse(app.buttons["chat-pinned-prompt"].exists)

        title.tap()
        XCTAssertTrue(app.buttons[goToPrompt].waitForExistence(timeout: 5))
        XCTAssertEqual(title.value as? String, "Expanded")

        app.buttons[goToPrompt].tap()
        XCTAssertTrue(app.buttons[goToPrompt].waitForNonExistence(timeout: 5))
        XCTAssertEqual(title.value as? String, "Collapsed")
    }

    @MainActor
    func testPanelTogglesFavoriteAndClosesOnATapOutside() {
        let (app, title) = launch()
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        title.tap()

        let star = app.buttons["chat-favorite-button"]
        XCTAssertTrue(star.waitForExistence(timeout: 5))
        XCTAssertEqual(star.label, "Add to Favorites")
        star.tap()
        XCTAssertEqual(star.label, "Remove from Favorites")
        star.tap()

        app.buttons["Close the prompt"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
        XCTAssertTrue(star.waitForNonExistence(timeout: 5))
    }
}
