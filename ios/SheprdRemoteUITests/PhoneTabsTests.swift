import UIKit
import XCTest

/// A phone's tabs: the avatar opens the account sheet, New Workspace sits
/// in the bar above the tabs and folds into a + as the list scrolls down,
/// and the Search tab finds chats and GitHub items.
final class PhoneTabsTests: XCTestCase {
    @MainActor
    func testAccessoryFoldsOnScrollAndSearchFindsGitHub() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-gitHubDemo", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let newWorkspace = app.buttons["newWorkspace"].firstMatch
        XCTAssertTrue(newWorkspace.waitForExistence(timeout: 10))
        XCTAssertEqual(newWorkspace.label, "New Workspace")
        attach(app, "Home, New Workspace across the bar")

        // Scrolling down folds it into a + beside the minimized tabs,
        // much narrower than across the bar; it stays a tap away.
        let across = newWorkspace.frame.width
        app.swipeUp(velocity: .fast)
        let folded = expectation(for: NSPredicate { _, _ in
            newWorkspace.exists && newWorkspace.frame.width < across * 0.5
        }, evaluatedWith: nil)
        wait(for: [folded], timeout: 5)
        XCTAssertTrue(newWorkspace.isHittable)
        attach(app, "Home scrolled, New Workspace folded")
        app.swipeDown(velocity: .fast)

        // The avatar opens the account sheet.
        app.buttons["account"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Pair a Computer"].waitForExistence(timeout: 5))
        app.buttons["Close"].firstMatch.tap()

        // Search finds pull requests and issues too.
        app.tabBars.buttons["Search"].firstMatch.tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("relay")
        XCTAssertTrue(app.staticTexts["Pull Requests"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Issues"].exists)
        attach(app, "Search: relay")
    }

    @MainActor
    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
