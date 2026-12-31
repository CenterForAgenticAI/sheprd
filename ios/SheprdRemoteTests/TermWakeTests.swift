import XCTest
@testable import SheprdRemote

@MainActor
final class TermWakeTests: XCTestCase {
    func testFloodQueuesOneWakeAndCanWakeAgainAfterDelivery() async {
        var calls = 0
        let wake = TermWake { calls += 1 }
        for _ in 0..<2_400 { wake.request() }
        await drainMainQueue()
        XCTAssertEqual(calls, 1)
        wake.request()
        await drainMainQueue()
        XCTAssertEqual(calls, 2)
    }

    private func drainMainQueue() async {
        await withCheckedContinuation { done in
            DispatchQueue.main.async { done.resume() }
        }
    }
}
