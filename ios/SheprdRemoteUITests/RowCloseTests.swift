import UIKit
import XCTest

/// Closing a chat by its row's swipe asks in a dialog beside that row,
/// rather than in the middle of the list.
final class RowCloseTests: XCTestCase {
    @MainActor
    func testWorkspaceRowAsksBesideItself() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad lists workspaces in its sidebar.")
        let app = launch("-tab", "workspaces")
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
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad lists chats in its sidebar.")
        let app = launch()
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10))
        try assertAsksBeside(app.cells.element(boundBy: 1), button: "Close Chat", in: app)
    }

    /// The workspace opened from a chat's header is a sheet on the iPad.
    @MainActor
    func testWorkspaceSheetRowAsksBesideItselfAndTellsRefusal() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "The phone pushes the workspace.")
        let app = launch()
        // A chat from the sidebar, then the workspace from its header.
        let chat = app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).firstMatch
        XCTAssertTrue(chat.waitForExistence(timeout: 10))
        chat.tap()
        let workspace = app.buttons["Go to forecast"].firstMatch
        XCTAssertTrue(workspace.waitForExistence(timeout: 10))
        workspace.tap()
        XCTAssertTrue(app.navigationBars.buttons["Done"].waitForExistence(timeout: 5))
        let row = try XCTUnwrap(app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).allElementsBoundByIndex.first(where: \.isHittable))
        try assertAsksBeside(row, button: "Close Chat", in: app)
    }

    @MainActor
    private func launch(_ arguments: String...) -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-provisionalAlerts", "YES",
                               "-AppleLanguages", "(en)"] + arguments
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
        attachScreen()
        let gap = max(popover.frame.minY - frame.maxY, frame.minY - popover.frame.maxY)
        XCTAssertLessThan(gap, 40, "The dialog \(popover.frame) is away from its row \(frame)")
        // The demo refuses to close, which shows over whatever asked, such
        // as the iPad's workspace sheet.
        confirm.tap()
        let refusal = app.alerts["It did not close"]
        XCTAssertTrue(refusal.waitForExistence(timeout: 5))
        XCTAssertTrue(refusal.buttons.firstMatch.isHittable)
        attachScreen()
    }

    @MainActor
    private func attachScreen() {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
    }
}
