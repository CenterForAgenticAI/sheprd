import XCTest

final class ChatLinkMenuTests: XCTestCase {
    @MainActor
    func testCopyLivesInSessionInsteadOfTheToolbar() {
        let app = launch(["-demoChat", "c1"])
        let session = app.buttons["chat-bar-session"]
        XCTAssertTrue(session.waitForExistence(timeout: 10))
        let copy = app.buttons["chat-copy-link"]
        XCTAssertFalse(copy.exists)
        session.tap()
        XCTAssertTrue(copy.waitForExistence(timeout: 5))
        copy.tap()
        XCTAssertTrue(app.navigationBars["Session"].exists)
    }

    @MainActor
    func testCopyFromHomeDoesNotOpenTheChat() {
        let app = launch()
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.press(forDuration: 1)
        let copy = app.buttons["Copy chat link"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 5))
        copy.tap()
        let toast = app.descendants(matching: .any)["chat-link-copied"]
        XCTAssertTrue(toast.waitForExistence(timeout: 3))
        XCTAssertTrue(row.isHittable)
        XCTAssertFalse(app.buttons["chat-bar-session"].exists)
    }

    @MainActor
    private func launch(_ arguments: [String] = []) -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-provisionalAlerts", "YES",
                               "-AppleLanguages", "(en)"] + arguments
        app.launch()
        return app
    }
}
