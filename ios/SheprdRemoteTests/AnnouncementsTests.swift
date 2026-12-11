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

    private static let now = Date(timeIntervalSince1970: 1_000)

    private func announcements() -> Announcements {
        Announcements(defaults: defaults, clock: { Self.now })
    }

    private func answer(
        serial: UInt64, id: String?, title: String = "T", published: UInt64 = 1, expires: UInt64 = 5_000
    ) throws -> Announcement {
        let message = id.map {
            #"{"id":"\#($0)","level":"warning","title":"\#(title)","body":"B","link":null,"published":\#(published),"expires":\#(expires)}"#
        } ?? "null"
        return try JSONDecoder().decode(Announcement.self, from: Data(#"{"serial":\#(serial),"expires":9999,"message":\#(message)}"#.utf8))
    }

    func testCloseThenUndoShowsTheMessageAgainAndKeepsIt() throws {
        let announcements = announcements()
        announcements.received(.success(try answer(serial: 3, id: "m")))
        XCTAssertEqual(announcements.shown?.id, "m")

        announcements.close()
        XCTAssertNil(announcements.shown)
        XCTAssertEqual(announcements.closed?.id, "m")
        XCTAssertEqual(Announcements(defaults: defaults).memory.closed?.id, "m")

        announcements.undo()
        XCTAssertEqual(announcements.shown?.id, "m")
        XCTAssertNil(announcements.closed)
        XCTAssertNil(Announcements(defaults: defaults).memory.closed)
    }

    func testUndoNeverReplacesANewerMessage() throws {
        let announcements = announcements()
        announcements.received(.success(try answer(serial: 3, id: "a", published: 10)))
        announcements.close()
        // A newer message arrives while the Undo toast is still up.
        announcements.received(.success(try answer(serial: 4, id: "b", published: 20)))
        XCTAssertEqual(announcements.shown?.id, "b")
        announcements.undo()
        XCTAssertEqual(announcements.shown?.id, "b")
        XCTAssertNil(announcements.memory.closed)
    }

    func testAnExpiredMessageIsNotShownAndIsTakenDown() throws {
        let announcements = announcements()
        announcements.received(.success(try answer(serial: 3, id: "old", expires: 1_000)))
        XCTAssertNil(announcements.shown)
        announcements.received(.success(try answer(serial: 4, id: "live", expires: 1_001)))
        XCTAssertEqual(announcements.shown?.id, "live")
        let later = Announcements(defaults: defaults, clock: { Date(timeIntervalSince1970: 1_001) })
        later.received(.success(try answer(serial: 4, id: "live", expires: 1_001)))
        XCTAssertNil(later.shown)
    }

    func testAnOlderMessageStaysHiddenOnceTheClosedOneIsGone() throws {
        let announcements = announcements()
        announcements.received(.success(try answer(serial: 3, id: "new", published: 20)))
        announcements.close()
        announcements.forgetClosed()
        announcements.received(.success(try answer(serial: 4, id: "old", published: 10)))
        XCTAssertNil(announcements.shown)
    }

    func testKeepsTheNewestSerialAndHidesAClosedOrFailedMessage() throws {
        let announcements = announcements()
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
