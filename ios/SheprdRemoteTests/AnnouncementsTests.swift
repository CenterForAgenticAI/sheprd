import Foundation
import SheprdFleetLog
import XCTest
@testable import SheprdRemote

@MainActor
final class AnnouncementsTests: XCTestCase {
    private var defaults: UserDefaults!
    private let suite = "AnnouncementsTests"

    override func setUp() {
        super.setUp()
        defaults = UserDefaults(suiteName: suite)
        defaults.removePersistentDomain(forName: suite)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suite)
        super.tearDown()
    }

    private func answer(serial: UInt64, id: String?) throws -> Announcement {
        let message = id.map { #"{"id":"\#($0)","level":"warning","title":"T","body":"B","link":null,"published":1}"# } ?? "null"
        return try JSONDecoder().decode(Announcement.self, from: Data(#"{"serial":\#(serial),"expires":9,"message":\#(message)}"#.utf8))
    }

    func testCloseThenUndoShowsTheMessageAgainAndKeepsIt() throws {
        let announcements = Announcements(defaults: defaults)
        announcements.received(.success(try answer(serial: 3, id: "m")))
        XCTAssertEqual(announcements.shown?.id, "m")

        announcements.close()
        XCTAssertNil(announcements.shown)
        XCTAssertEqual(announcements.closed?.id, "m")
        XCTAssertEqual(Announcements(defaults: defaults).memory.dismissed, ["m"])

        announcements.undo()
        XCTAssertEqual(announcements.shown?.id, "m")
        XCTAssertNil(announcements.closed)
        XCTAssertEqual(Announcements(defaults: defaults).memory.dismissed, [])
    }

    func testKeepsTheNewestSerialAndHidesAClosedOrFailedMessage() throws {
        let announcements = Announcements(defaults: defaults)
        announcements.received(.success(try answer(serial: 5, id: "m")))
        announcements.close()
        announcements.forgetClosed()
        XCTAssertNil(announcements.closed)
        // Closed while a fetch was on its way: still hidden.
        announcements.received(.success(try answer(serial: 4, id: "m")))
        XCTAssertNil(announcements.shown)
        XCTAssertEqual(Announcements(defaults: defaults).memory.kept, 5)

        announcements.received(.success(try answer(serial: 6, id: "n")))
        XCTAssertEqual(announcements.shown?.id, "n")
        announcements.received(.failure(URLError(.notConnectedToInternet)))
        XCTAssertNil(announcements.shown)
        XCTAssertEqual(Announcements(defaults: defaults).memory.kept, 6)
    }

    func testFetchesAtMostOnceAnHour() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        XCTAssertTrue(Announcements.due(last: nil, now: now))
        XCTAssertFalse(Announcements.due(last: now.addingTimeInterval(-3599), now: now))
        XCTAssertTrue(Announcements.due(last: now.addingTimeInterval(-3600), now: now))
    }
}
