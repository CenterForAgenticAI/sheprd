import UIKit
import XCTest

final class ComputerHardwareTests: XCTestCase {
    /// A computer's page lists its core count and memory total, which the
    /// demo's Studio sends with its load.
    @MainActor
    func testTheComputerPageShowsCoresAndMemory() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Opens the page from the iPhone's Workspaces tab.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-tab", "workspaces",
                               "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()
        let more = app.buttons["Studio actions"]
        XCTAssertTrue(more.waitForExistence(timeout: 10))
        more.tap()
        app.buttons["Computer Details"].tap()
        // A labelled row reads its value as one element or two, so look
        // for the text in labels and values alike.
        func shows(_ text: String) -> Bool {
            app.descendants(matching: .any)
                .matching(NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", text, text))
                .firstMatch.exists
        }
        XCTAssertTrue(app.staticTexts["Cores"].waitForExistence(timeout: 5))
        XCTAssertTrue(shows("12"))
        XCTAssertTrue(shows("Memory"))
        XCTAssertTrue(shows("64 GB"))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "Computer page with cores and memory"
        shot.lifetime = .keepAlways
        add(shot)
    }
}
