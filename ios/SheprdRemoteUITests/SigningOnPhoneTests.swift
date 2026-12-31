import XCTest

/// Settings > Commit Signing, when this device signs.
final class SigningOnPhoneTests: XCTestCase {
    private func launch(_ demo: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-tab", "settings", "-openSigning", "YES", "-signingDemo", demo]
        app.launch()
        return app
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    /// The last step makes the change, and shows it at once.
    @MainActor
    func testSwitchingTakesTheLastStep() {
        let app = launch("setup")
        let switching = app.buttons["I Added It: Switch"]
        XCTAssertTrue(switching.waitForExistence(timeout: 20))
        switching.tap()
        let phone = app.buttons["signing-phone"]
        XCTAssertTrue(phone.waitForExistence(timeout: 5))
        expectation(for: NSPredicate(format: "selected == true"), evaluatedWith: phone)
        waitForExpectations(timeout: 5)
        keep("switched")
    }

    /// It lists what signs, and the computer that still could alone.
    @MainActor
    func testTheKeysThatSignAreListed() {
        let app = launch("phone")
        XCTAssertTrue(app.buttons["signing-phone"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["signing-phone"].isSelected)
        app.swipeUp()
        app.swipeUp()
        XCTAssertTrue(app.staticTexts["Can sign without you until its key is removed"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Make Key"].exists)
        keep("lower")
    }

    /// A request swiped away can still be answered before it runs out.
    @MainActor
    func testARequestSwipedAwayOpensAgain() {
        let app = launch("checked")
        let sheet = app.staticTexts["Sign this commit?"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 20))
        app.swipeDown(velocity: .fast)
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 5))
        let waiting = app.buttons["signing-waiting"]
        XCTAssertTrue(waiting.waitForExistence(timeout: 5))
        keep("waiting")
        waiting.tap()
        XCTAssertTrue(sheet.waitForExistence(timeout: 5))
    }
}
