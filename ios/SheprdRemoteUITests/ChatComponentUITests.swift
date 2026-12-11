import XCTest

/// A Luau component an agent shows in a chat: its controls work, and what
/// it sends waits in the message box.
final class ChatComponentUITests: XCTestCase {
    @MainActor
    func testAResultWaitsInTheMessageBox() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-sampleChat", "components", "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let use = app.buttons["Use these"].firstMatch
        XCTAssertTrue(use.waitForExistence(timeout: 15))
        use.tap()
        let typed = app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "The component sent a result: \"Merge #2201\"")).firstMatch
        XCTAssertTrue(typed.waitForExistence(timeout: 5))

        app.buttons["Show code"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Run component"].firstMatch.waitForExistence(timeout: 5))
    }
}
