import XCTest

final class ServerDeployScrollTests: XCTestCase {
    @MainActor
    func testServerDeployLayoutAndProgressUnderButton() {
        let app = XCUIApplication()
        app.launchArguments = [
            "-demo", "YES",
            "-openPair", "YES",
            "-openServerDeploy", "YES",
            "-demoServerDeploy", "YES",
            "-provisionalAlerts", "YES",
        ]
        app.launch()

        XCTAssertTrue(app.navigationBars["Deploy Server"].waitForExistence(timeout: 10))

        // Browse All Sizes is a dedicated prominent row in Server Size and opens All Droplet Sizes.
        let allSizesButton = app.buttons["server-deploy-all-sizes"]
        for _ in 0..<4 where !allSizesButton.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(allSizesButton.waitForExistence(timeout: 5))
        XCTAssertTrue(allSizesButton.isHittable)

        let sizesShot = XCTAttachment(screenshot: app.screenshot())
        sizesShot.name = "All sizes row"
        sizesShot.lifetime = .keepAlways
        add(sizesShot)

        allSizesButton.tap()
        XCTAssertTrue(app.navigationBars["All Droplet Sizes"].waitForExistence(timeout: 5))
        app.buttons["Done"].tap()
        XCTAssertTrue(app.navigationBars["Deploy Server"].waitForExistence(timeout: 5))

        // Scroll to the bottom where Deploy and Sign Out live.
        let deployButton = app.buttons["server-deploy-button"]
        for _ in 0..<6 where !deployButton.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(deployButton.waitForExistence(timeout: 5))
        XCTAssertTrue(deployButton.isHittable, "Deploy button should be reachable at the bottom")

        deployButton.tap()

        // Without scrolling again, the Deploying card and its Cancel button must
        // appear right under the Deploy button and be visible on screen.
        let cancelButton = app.buttons["Cancel Deploy"]
        XCTAssertTrue(cancelButton.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Creating DigitalOcean droplet…"].exists)
        XCTAssertTrue(cancelButton.isHittable, "Deploying progress should scroll into view under the button")
        XCTAssertGreaterThanOrEqual(
            cancelButton.frame.minY,
            deployButton.frame.maxY,
            "Deploying progress must render under the Deploy button, not at the top"
        )

        let deployShot = XCTAttachment(screenshot: app.screenshot())
        deployShot.name = "Deploying under button"
        deployShot.lifetime = .keepAlways
        add(deployShot)

        cancelButton.tap()
        XCTAssertFalse(cancelButton.exists)
        XCTAssertTrue(deployButton.isEnabled)

        // Sign Out lives all the way at the bottom, below the Deploy button.
        let signOutButton = app.buttons["server-deploy-sign-out"]
        for _ in 0..<4 where !signOutButton.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(signOutButton.waitForExistence(timeout: 5))
        XCTAssertTrue(signOutButton.isHittable)
        XCTAssertGreaterThanOrEqual(
            signOutButton.frame.minY,
            deployButton.frame.maxY,
            "Sign Out must sit at the bottom below the Deploy button"
        )

        let signOutShot = XCTAttachment(screenshot: app.screenshot())
        signOutShot.name = "Sign out at bottom"
        signOutShot.lifetime = .keepAlways
        add(signOutShot)
    }

    /// Hiding a running deploy lands on Workspaces, which lists the new server
    /// before it has installed anything or paired.
    @MainActor
    func testHiddenDeployShowsInWorkspaces() {
        startDeployThenClose(named: "Deploying server in Workspaces") { app in
            app.navigationBars["Deploy Server"].buttons["Hide"].tap()
        }
    }

    /// Swiping the sheet away lands on Workspaces too.
    @MainActor
    func testSwipedAwayDeployShowsInWorkspaces() {
        startDeployThenClose(named: "Swiped deploy in Workspaces") { app in
            // Drag the sheet by its title bar, as a person pulls it down.
            let bar = app.navigationBars["Deploy Server"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            bar.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)))
        }
    }

    @MainActor
    private func startDeployThenClose(named name: String, close: (XCUIApplication) -> Void) {
        let app = XCUIApplication()
        app.launchArguments = [
            "-demo", "YES",
            "-openPair", "YES",
            "-openServerDeploy", "YES",
            "-demoServerDeploy", "YES",
            "-provisionalAlerts", "YES",
        ]
        app.launch()

        XCTAssertTrue(app.navigationBars["Deploy Server"].waitForExistence(timeout: 10))
        let deployButton = app.buttons["server-deploy-button"]
        for _ in 0..<6 where !deployButton.isHittable {
            app.swipeUp()
        }
        XCTAssertTrue(deployButton.isHittable)
        deployButton.tap()
        XCTAssertTrue(app.buttons["Cancel Deploy"].waitForExistence(timeout: 5))

        close(app)
        // The sheet shows the same step text, so it must be gone before the row counts.
        XCTAssertTrue(
            app.navigationBars["Deploy Server"].waitForNonExistence(timeout: 5),
            "Closing the deploy sheet must dismiss it"
        )

        let row = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", "Creating DigitalOcean droplet"))
            .firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), "Workspaces must list the server being deployed")
        XCTAssertTrue(row.isHittable)

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
