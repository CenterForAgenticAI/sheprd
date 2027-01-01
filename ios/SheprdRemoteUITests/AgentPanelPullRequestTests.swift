import XCTest

final class AgentPanelPullRequestTests: XCTestCase {
    @MainActor
    func testMentionedPullRequestOpensInActivityAndReturnsToList() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = [
            "-sampleChat", "activity", "-agentPanel", "large", "-agentPanelPage", "pullRequests",
            "-gitHubDemo", "YES", "-provisionalAlerts", "YES", "-AppleLanguages", "(en)",
        ]
        app.launch()

        XCTAssertTrue(app.staticTexts["Mentioned"].waitForExistence(timeout: 10))
        let merged = app.buttons["activity-pr-sheprd-labs/herdr-site-209"]
        XCTAssertTrue(merged.waitForExistence(timeout: 5))
        merged.tap()

        let detail = app.navigationBars["#209"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        detail.buttons.firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Pull requests"].waitForExistence(timeout: 5))
        XCTAssertTrue(merged.waitForExistence(timeout: 5))
    }
}
