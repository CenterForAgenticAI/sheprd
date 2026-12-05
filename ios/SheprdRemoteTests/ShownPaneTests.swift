import XCTest
@testable import SheprdRemote

/// The fleet knows which chat or terminal a screen shows, so an alert
/// for it stays quiet while the app is in front.
@MainActor
final class ShownPaneTests: XCTestCase {
    func testAChatOrTerminalIsShownWhileAScreenHasItOpen() {
        let fleet = Fleet(sessions: Sessions())
        let chat = PaneKey(device: "shown-test", pane: "w1:p1")
        let term = PaneKey(device: "shown-test", pane: "w1:p2")
        XCTAssertFalse(fleet.shows(chat))

        let first = fleet.openChat(chat)
        // A second iPad window on the same chat.
        _ = fleet.openChat(chat)
        XCTAssertTrue(fleet.shows(chat))
        XCTAssertFalse(fleet.shows(term))
        XCTAssertFalse(fleet.shows(PaneKey(device: "other", pane: chat.pane)), "pane ids are per computer")

        fleet.closeChat(first)
        XCTAssertTrue(fleet.shows(chat), "the other window still shows it")
        fleet.closeChat(first)
        XCTAssertFalse(fleet.shows(chat))

        let terminal = fleet.openTerm(term)
        XCTAssertTrue(fleet.shows(term))
        fleet.closeTerm(terminal)
        XCTAssertFalse(fleet.shows(term))
    }
}
