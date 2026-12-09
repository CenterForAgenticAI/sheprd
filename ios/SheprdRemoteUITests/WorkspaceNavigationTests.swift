import UIKit
import XCTest

/// A workspace opened from the Workspaces tab's UIKit list goes on the
/// stack's path, so what it opens in turn shows above it, rather than
/// going on the path beneath it and leaving the workspace on top.
final class WorkspaceNavigationTests: XCTestCase {
    @MainActor
    func testWorkspaceOpensChangesAndTerminalAboveIt() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "The iPad opens a workspace's tabs beside its sidebar.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-tab", "workspaces",
                               "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        // forecast's main checkout, the row with the demo's pull request.
        let forecast = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH 'main' AND label CONTAINS 'Pull request 412'")).firstMatch
        XCTAssertTrue(forecast.waitForExistence(timeout: 10))
        forecast.tap()

        // The second push, from the workspace screen, shows.
        let changes = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Changes'")).firstMatch
        XCTAssertTrue(changes.waitForExistence(timeout: 5))
        changes.tap()
        XCTAssertTrue(app.staticTexts["ForecastWidget.swift"].waitForExistence(timeout: 5))
        XCTAssertFalse(changes.isHittable, "The workspace screen stayed on top of Changes")

        // A third, from Changes to a file's diff.
        app.staticTexts["ForecastWidget.swift"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'ForecastStore'")).firstMatch.waitForExistence(timeout: 5))

        // Back twice returns to the workspace, which opens its terminal.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        let terminal = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'zsh'")).firstMatch
        XCTAssertTrue(terminal.waitForExistence(timeout: 5))
        terminal.tap()
        XCTAssertTrue(app.navigationBars["zsh"].waitForExistence(timeout: 5))
        XCTAssertFalse(terminal.isHittable, "The workspace screen stayed on top of its terminal")
    }
}
