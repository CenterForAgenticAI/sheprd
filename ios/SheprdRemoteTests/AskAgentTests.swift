import XCTest
@testable import SheprdRemote

/// Asking an agent for what a search missed, on the demo's computers,
/// which refuse it.
@MainActor
final class AskAgentTests: XCTestCase {
    func testAskingShowsAtOnceAndAFailureGivesTheButtonBack() async throws {
        let model = AppModel()
        model.startDemo()
        XCTAssertFalse(model.canAskAgent(toFind: " "))
        XCTAssertTrue(model.canAskAgent(toFind: "analyrics"))

        model.askAgent(toFind: "analyrics")
        XCTAssertTrue(model.askingAgent)
        XCTAssertNil(model.askAgentProblem("analyrics"))

        for _ in 0..<200 where model.askingAgent { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertFalse(model.askingAgent)
        XCTAssertEqual(model.askAgentProblem("analyrics"), FleetError.demo.localizedDescription)
        XCTAssertNil(model.askAgentProblem("another search"))
    }
}
