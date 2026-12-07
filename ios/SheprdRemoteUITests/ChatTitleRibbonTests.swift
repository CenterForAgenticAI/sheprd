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
}
