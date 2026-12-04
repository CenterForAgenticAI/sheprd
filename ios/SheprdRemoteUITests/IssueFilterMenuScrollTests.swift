import XCTest

/// iOS scrolls a menu drawn again while open back to its top, so the
/// filter menu must not be drawn again when the lists are set again.
final class IssueFilterMenuScrollTests: XCTestCase {
    @MainActor
    func testTheOpenFilterMenuKeepsItsPlaceWhileTheListsAreSetAgain() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = [
            "-tab", "pullRequests", "-githubTabSection", "issues", "-gitHubDemo", "signedIn",
            "-gitHubDemoRefreshes", "YES", "-AppleLanguages", "(en)",
            // Large text, so the menu is taller than the screen and scrolls.
            "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL",
        ]
        app.launch()
        let filter = app.buttons["Filter issues"]
        // A run before may have left it filtered.
        if !filter.waitForExistence(timeout: 10) {
            app.buttons["Filter issues, filtered"].tap()
            app.buttons["Show Open Issues"].tap()
        }
        XCTAssertTrue(filter.waitForExistence(timeout: 5))
        filter.tap()
        let closed = app.buttons["Closed"]
        XCTAssertTrue(closed.waitForExistence(timeout: 5))
        let top = closed.frame.minY

        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.45)).press(
            forDuration: 0.05,
            thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.05)),
            withVelocity: .slow,
            thenHoldForDuration: 0.1
        )
        sleep(1)
        let scrolled = closed.frame.minY
        XCTAssertLessThan(scrolled, top - 50, "The menu did not stay scrolled")
        // Ten times the lists are set again.
        sleep(3)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "Filter menu scrolled"
        shot.lifetime = .keepAlways
        add(shot)
        XCTAssertEqual(closed.frame.minY, scrolled, accuracy: 2, "The menu jumped back")
    }
}
