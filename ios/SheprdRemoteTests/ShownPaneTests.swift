import XCTest
@testable import SheprdRemote

/// The fleet knows which chat or terminal a screen in a window in front
/// shows, so an alert for it stays quiet while the app is in front.
@MainActor
final class ShownPaneTests: XCTestCase {
    func testAPaneIsShownWhileAScreenInFrontReadsIt() {
        let fleet = Fleet(sessions: Sessions())
        let chat = PaneKey(device: "shown-test", pane: "w1:p1")
        let term = PaneKey(device: "shown-test", pane: "w1:p2")
        let front = UUID(), back = UUID(), terminal = UUID()
        XCTAssertFalse(fleet.shows(chat))

        // Two iPad windows show the chat, one of them in the background.
        fleet.reading(chat, by: front, true)
        fleet.reading(chat, by: back, false)
        XCTAssertTrue(fleet.shows(chat))
        XCTAssertFalse(fleet.shows(term))
        XCTAssertFalse(fleet.shows(PaneKey(device: "other", pane: chat.pane)), "pane ids are per computer")

        // The front window goes to the background: nobody reads it now,
        // though both screens keep it open.
        fleet.reading(chat, by: front, false)
        XCTAssertFalse(fleet.shows(chat))

        fleet.reading(chat, by: back, true)
        XCTAssertTrue(fleet.shows(chat))
        fleet.reading(chat, by: back, true)
        fleet.reading(chat, by: back, false)
        XCTAssertFalse(fleet.shows(chat), "a screen counts once")

        fleet.reading(term, by: terminal, true)
        XCTAssertTrue(fleet.shows(term))
        fleet.reading(term, by: terminal, false)
        XCTAssertFalse(fleet.shows(term))
    }
}
