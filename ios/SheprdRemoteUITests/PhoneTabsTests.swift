import UIKit
import XCTest

/// A phone's tabs: the avatar opens the account sheet, Ask and New
/// Workspace sit in the bar above the tabs and fold as the list scrolls down,
/// and the Search tab finds chats and GitHub items.
final class PhoneTabsTests: XCTestCase {
    @MainActor
    func testAccessoryFoldsOnScrollAndSearchFindsGitHub() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-gitHubDemo", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        XCTAssertTrue(app.buttons["newWorkspace"].firstMatch.waitForExistence(timeout: 10))
        XCTAssertEqual(app.buttons["newWorkspace"].firstMatch.label, "New Workspace")
        let ask = app.buttons["ask"].firstMatch
        XCTAssertTrue(ask.exists)
        attach(app, "Home, Ask across the bar")

        // Search is a button of its own beside the tabs, not one of them.
        let search = app.buttons["Search"].firstMatch
        let gitHub = app.buttons["GitHub"].firstMatch
        XCTAssertGreaterThan(search.frame.minX - gitHub.frame.maxX, 8)

        // Scrolling down folds it in beside the minimized tabs: it
        // leaves its bar above them for their row, still a tap away.
        let above = ask.frame
        app.swipeUp(velocity: .fast)
        let folded = expectation(for: NSPredicate { _, _ in
            ask.exists && ask.frame.minY >= above.maxY
        }, evaluatedWith: nil)
        wait(for: [folded], timeout: 5)
        XCTAssertTrue(ask.isHittable)
        attach(app, "Home scrolled, Ask folded")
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

    /// What is typed in the quick question stays when it is closed, and a
    /// question the demo cannot ask says why and keeps its words.
    @MainActor
    func testAskKeepsItsWords() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Exercises the iPhone tab bar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let ask = app.buttons["ask"].firstMatch
        XCTAssertTrue(ask.waitForExistence(timeout: 10))
        ask.tap()
        let field = app.descendants(matching: .any)["askField"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        field.typeText("Which flags?")
        attach(app, "Ask, typed")
        app.buttons["Close"].firstMatch.tap()
        XCTAssertTrue(ask.waitForExistence(timeout: 5))
        ask.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertEqual(field.value as? String, "Which flags?")
    }

    @MainActor
    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
