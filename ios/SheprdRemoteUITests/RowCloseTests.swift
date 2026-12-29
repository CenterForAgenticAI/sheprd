import UIKit
import XCTest

/// Closing a chat by its row's swipe asks in a dialog beside that row,
/// rather than in the middle of the list.
final class RowCloseTests: XCTestCase {
    @MainActor
    func testWorkspaceRowAsksBesideItself() throws {
        let app = try launch(tab: "workspaces")
        let forecast = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH 'main' AND label CONTAINS 'Pull request 412'")).firstMatch
        XCTAssertTrue(forecast.waitForExistence(timeout: 10))
        forecast.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Changes'")).firstMatch.waitForExistence(timeout: 5))
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'Ship the widget fix'")).firstMatch
        try assertAsksBeside(row, button: "Close Chat", in: app)
    }

    @MainActor
    func testHomeRowAsksBesideItself() throws {
        let app = try launch(tab: "chats")
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10))
        try assertAsksBeside(app.cells.element(boundBy: 1), button: "Close Chat", in: app)
    }

    @MainActor
    private func launch(tab: String) throws -> XCUIApplication {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad lists chats in its sidebar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-tab", tab,
                               "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        return app
    }

    @MainActor
    private func assertAsksBeside(_ row: XCUIElement, button: String, in app: XCUIApplication) throws {
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        let frame = row.frame
        row.swipeLeft(velocity: .slow)
        let close = app.buttons["Close"].firstMatch
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        close.tap()
        let confirm = app.buttons[button].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        // The popover's own bounds, settled after its animation.
        let popover = app.popovers.firstMatch.exists ? app.popovers.firstMatch : app.sheets.firstMatch
        XCTAssertTrue(popover.exists)
        Thread.sleep(forTimeInterval: 1)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
        let gap = max(popover.frame.minY - frame.maxY, frame.minY - popover.frame.maxY)
        XCTAssertLessThan(gap, 40, "The dialog \(popover.frame) is away from its row \(frame)")
    }
}
