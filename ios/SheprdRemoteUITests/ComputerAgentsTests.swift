import UIKit
import XCTest

final class ComputerAgentsTests: XCTestCase {
    @MainActor
    func testComputerPageShowsCodingAgentsAndSignInSheet() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "Opens Computer Details from Settings on iPhone.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-hideDemoBar", "YES", "-tab", "settings",
                               "-provisionalAlerts", "YES", "-AppleLanguages", "(en)"]
        app.launch()

        let computersRow = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Computers'")).firstMatch
        XCTAssertTrue(computersRow.waitForExistence(timeout: 10))
        computersRow.tap()

        let studioRow = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Studio'")).firstMatch
        XCTAssertTrue(studioRow.waitForExistence(timeout: 5))
        studioRow.tap()

        XCTAssertTrue(app.staticTexts["Cores"].waitForExistence(timeout: 5))
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.72))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.28))
        start.press(forDuration: 0.05, thenDragTo: end)
        XCTAssertTrue(app.staticTexts["Coding Agents"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Claude"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Gemini"].waitForExistence(timeout: 5))
        let signIn = app.buttons["Sign In"].firstMatch
        XCTAssertTrue(signIn.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Install"].firstMatch.waitForExistence(timeout: 5))

        let listShot = XCTAttachment(screenshot: app.screenshot())
        listShot.name = "Computer page coding agents"
        listShot.lifetime = .keepAlways
        add(listShot)

        signIn.tap()
        XCTAssertTrue(app.navigationBars["Sign in to Gemini"].waitForExistence(timeout: 5))
        let googleMethod = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Sign in with Google'")).firstMatch
        XCTAssertTrue(googleMethod.waitForExistence(timeout: 5))

        let authShot = XCTAttachment(screenshot: app.screenshot())
        authShot.name = "Agent sign-in sheet"
        authShot.lifetime = .keepAlways
        add(authShot)
    }
}
