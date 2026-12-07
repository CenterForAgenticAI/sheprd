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
