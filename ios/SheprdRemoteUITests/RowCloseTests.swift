import UIKit
import XCTest

/// Closing a chat by its row's swipe asks in a dialog beside that row,
/// rather than in the middle of the list.
final class RowCloseTests: XCTestCase {
    @MainActor
    func testWorkspaceRowAsksBesideItself() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad lists workspaces in its sidebar.")
        let app = launch("-tab", "workspaces")
        openForecast(app)
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'Ship the widget fix'")).firstMatch
        try assertAsksBeside(row, button: "Close Chat", in: app)
    }

    @MainActor
    func testHomeRowAsksBesideItself() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad's sidebar offers no Close.")
        let app = launch()
        XCTAssertTrue(app.cells.firstMatch.waitForExistence(timeout: 10))
        try assertAsksBeside(app.cells.element(boundBy: 1), button: "Close Chat", in: app)
    }

    @MainActor
    func testHomeMenuAsksBesideItsRow() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad's sidebar offers no Close.")
        let app = launch()
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'Show the chart legend'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        let frame = row.frame
        row.press(forDuration: 1)
        let item = app.buttons["Close Chat"].firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 5))
        item.tap()
        try assertDialog(beside: frame, button: "Close Chat", in: app)
    }

    @MainActor
    func testTerminalRowAsksToCloseItsTab() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad lists workspaces in its sidebar.")
        let app = launch("-tab", "workspaces")
        openForecast(app)
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'zsh'")).firstMatch
        for _ in 0..<4 where !row.exists || !row.isHittable { app.swipeUp(velocity: .slow) }
        try assertAsksBeside(row, button: "Close Tab", in: app)
    }

    /// A slow close shows on its row, and its refusal finds the person after
    /// they left the workspace.
    @MainActor
    func testSlowCloseShowsAndItsRefusalFollows() throws {
        let app = launch("-slowClose", "6")
        if UIDevice.current.userInterfaceIdiom == .pad {
            openWorkspaceSheet(app)
        } else {
            app.tabBars.buttons["Workspaces"].tap()
            openForecast(app)
        }
        let row = try XCTUnwrap(app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).allElementsBoundByIndex.first(where: \.isHittable))
        row.swipeLeft(velocity: .slow)
        app.buttons["Close"].firstMatch.tap()
        let confirm = app.buttons["Close Chat"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Closing'")).firstMatch.waitForExistence(timeout: 2))
        attachScreen()
        let leave = UIDevice.current.userInterfaceIdiom == .pad ? "Done" : "Back"
        app.navigationBars.buttons[leave].firstMatch.tap()
        XCTAssertFalse(app.alerts.firstMatch.exists)
        XCTAssertTrue(app.alerts["It did not close"].waitForExistence(timeout: 10))
        attachScreen()
    }

    /// Home's row shows a slow close too.
    @MainActor
    func testHomeRowShowsASlowClose() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad's sidebar offers no Close.")
        let app = launch("-slowClose", "4")
        let row = app.cells.containing(NSPredicate(format: "label CONTAINS 'Show the chart legend'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.swipeLeft(velocity: .slow)
        app.buttons["Close"].firstMatch.tap()
        let confirm = app.buttons["Close Chat"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()
        XCTAssertTrue(app.cells.matching(NSPredicate(format: "value == 'Closing'")).firstMatch.waitForExistence(timeout: 2))
        attachScreen()
        XCTAssertTrue(app.alerts["It did not close"].waitForExistence(timeout: 8))
        XCTAssertFalse(app.cells.matching(NSPredicate(format: "value == 'Closing'")).firstMatch.exists)
    }

    /// The workspace opened from a chat's header is a sheet on the iPad.
    @MainActor
    func testWorkspaceSheetRowAsksBesideItselfAndTellsRefusal() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "The phone pushes the workspace.")
        let app = launch()
        openWorkspaceSheet(app)
        let row = try XCTUnwrap(app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).allElementsBoundByIndex.first(where: \.isHittable))
        try assertAsksBeside(row, button: "Close Chat", in: app)
    }

    @MainActor
    private func openForecast(_ app: XCUIApplication) {
        let forecast = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH 'main' AND label CONTAINS 'Pull request 412'")).firstMatch
        XCTAssertTrue(forecast.waitForExistence(timeout: 10))
        forecast.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Changes'")).firstMatch.waitForExistence(timeout: 5))
    }

    @MainActor
    private func openWorkspaceSheet(_ app: XCUIApplication) {
        // A chat from the sidebar, then the workspace from its header.
        let chat = app.cells.containing(NSPredicate(format: "label CONTAINS 'Weather widget'")).firstMatch
        XCTAssertTrue(chat.waitForExistence(timeout: 10))
        chat.tap()
        let workspace = app.buttons["Go to forecast"].firstMatch
        XCTAssertTrue(workspace.waitForExistence(timeout: 10))
        workspace.tap()
        XCTAssertTrue(app.navigationBars.buttons["Done"].waitForExistence(timeout: 5))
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
        try assertDialog(beside: frame, button: button, in: app)
    }

    @MainActor
    private func assertDialog(beside frame: CGRect, button: String, in app: XCUIApplication) throws {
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
