import Foundation
import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

final class ServedBrowserTests: XCTestCase {
    func testPinnedTrustAnswersBothSessionAndTaskAuthChallenges() {
        let trust = PinnedTrust(fingerprint: DemoData.studio.fingerprint)
        // `URLSession.bytes(for:)` dispatches server-trust challenges only to
        // the task-level delegate method, bypassing the session-level one.
        XCTAssertTrue(trust.responds(to: #selector(URLSessionDelegate.urlSession(_:didReceive:completionHandler:))))
        XCTAssertTrue(trust.responds(to: #selector(URLSessionTaskDelegate.urlSession(_:task:didReceive:completionHandler:))))
    }

    func testFleetOfflineErrorSurvivesWebKitProcessBoundary() {
        let bridged = BrowserTabURL.schemeError(FleetError.offline("m4max"))
        let roundTripped = NSError(domain: bridged.domain, code: bridged.code, userInfo: bridged.userInfo)
        XCTAssertEqual(roundTripped.localizedDescription, "m4max is not connected.")
    }
}
