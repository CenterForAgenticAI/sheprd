import UIKit
import XCTest

/// A phone's tabs: the avatar opens the account sheet, and the floating New
/// Workspace shows only on a tab's first screen, also when a page opens
/// over it outside the tab's path (a pull request from the GitHub tab).
final class AccountSheetTests: XCTestCase {
    @MainActor
    func testAvatarOpensSheetAndNewWorkspaceLeavesPushedPages() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-gitHubDemo", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let newWorkspace = app.buttons["New Workspace"].firstMatch
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 10))

        app.buttons["account"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Pair a Computer"].waitForExistence(timeout: 5))
        app.buttons["Close"].firstMatch.tap()
        XCTAssertTrue(app.buttons["account"].firstMatch.waitForExistence(timeout: 5))

        app.tabBars.buttons["GitHub"].tap()
        let teleport = app.staticTexts["Teleport: carry checkpoints across hosts"]
        XCTAssertTrue(teleport.waitForExistence(timeout: 10))
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 5))
        teleport.tap()
        XCTAssertTrue(app.navigationBars["#1345"].waitForExistence(timeout: 5))
        XCTAssertFalse(newWorkspace.waitForExistence(timeout: 2), "New Workspace stays on the GitHub tab's first screen")
        app.navigationBars["#1345"].buttons.firstMatch.tap()
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 5))
    }
}
