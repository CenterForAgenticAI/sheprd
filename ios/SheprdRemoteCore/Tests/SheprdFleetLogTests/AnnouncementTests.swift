import Foundation
@testable import SheprdFleetLog
import Testing

struct AnnouncementTests {
    @Test func keepsOnlyANewerSerial() {
        var memory = AnnouncementMemory()
        memory.accept(serial: 5)
        #expect(memory.kept == 5)
        memory.accept(serial: 3)
        #expect(memory.kept == 5)
        memory.accept(serial: 5)
        #expect(memory.kept == 5)
        memory.accept(serial: 9)
        #expect(memory.kept == 9)
    }

    private func message(_ id: String, published: UInt64, expires: UInt64 = .max) -> Announcement.Message {
        Announcement.Message(id: id, level: .info, title: "T", body: "", link: nil, published: published, expires: expires)
    }

    @Test func keepsTheNewestClosedPlaceSoOlderMessagesStayHidden() {
        var memory = AnnouncementMemory()
        memory.close(message("b", published: 20))
        memory.close(message("a", published: 10))
        #expect(memory.closed == AnnouncementMemory.Closed(published: 20, id: "b"))
        #expect(memory.hides(message("b", published: 20)))
        #expect(memory.hides(message("a", published: 10)))
        // Same time: the id breaks the tie, as Rust orders them.
        #expect(memory.hides(message("a", published: 20)))
        #expect(!memory.hides(message("c", published: 20)))
        #expect(!memory.hides(message("z", published: 21)))
    }

    @Test func restorePutsBackWhatWasClosedBefore() {
        var memory = AnnouncementMemory(kept: 2)
        memory.close(message("a", published: 10))
        let before = memory.closed
        memory.close(message("b", published: 20))
        memory.restore(before)
        #expect(memory.closed == AnnouncementMemory.Closed(published: 10, id: "a"))
        #expect(memory.kept == 2)
    }

    @Test func aMessageExpiresAtItsTime() {
        let shown = message("m", published: 1, expires: 100)
        #expect(!shown.expired(at: Date(timeIntervalSince1970: 99)))
        #expect(shown.expired(at: Date(timeIntervalSince1970: 100)))
        #expect(!message("m", published: 1).expired(at: .distantFuture))
    }

    @Test func memoryRoundTripsThroughJSON() throws {
        var memory = AnnouncementMemory()
        memory.accept(serial: 7)
        memory.close(message("a", published: 3))
        let data = try JSONEncoder().encode(memory)
        #expect(try JSONDecoder().decode(AnnouncementMemory.self, from: data) == memory)
    }

    @Test func buildsTheRequestTheFFIExpects() throws {
        var memory = AnnouncementMemory()
        memory.accept(serial: 4)
        memory.close(message("old", published: 9))
        let request = Announcement.request(
            Data([0xfb, 0xff]), openpgp: nil, ed25519: Data([1, 2, 3]), now: 1_800_000_000,
            memory: memory, version: "1.4.2"
        )
        let object = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? [String: Any])
        #expect(object["call"] as? String == "current_announcement")
        #expect(object["file"] as? String == "-_8")
        #expect(object["openpgp"] is NSNull)
        #expect(object["ed25519"] as? String == "AQID")
        #expect(object["now"] as? Int == 1_800_000_000)
        #expect(object["kept"] as? Int == 4)
        #expect(object["platform"] as? String == "ios")
        #expect(object["version"] as? String == "1.4.2")
        let closed = try #require(object["closed"] as? [String: Any])
        #expect(closed["published"] as? Int == 9)
        #expect(closed["id"] as? String == "old")
        #expect(Set(object.keys).count == 9)

        let first = Announcement.request(Data(), openpgp: nil, ed25519: nil, now: 0, memory: AnnouncementMemory(), version: "1")
        let fresh = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(first)) as? [String: Any])
        #expect(fresh["kept"] is NSNull)
        #expect(fresh["closed"] is NSNull)
    }

    @Test func decodesTheAnswer() throws {
        let answer = Data("""
        {"serial":3,"expires":99,"message":{"id":"m","level":"critical","title":"T","body":"",
         "link":{"label":"Read","url":"https://sheprd.org"},"published":1,"expires":50}}
        """.utf8)
        let decoded = try JSONDecoder().decode(Announcement.self, from: answer)
        #expect(decoded.serial == 3)
        #expect(decoded.message?.level == .critical)
        #expect(decoded.message?.link?.label == "Read")
        #expect(decoded.message?.expires == 50)
        let none = try JSONDecoder().decode(Announcement.self, from: Data(#"{"serial":1,"expires":2,"message":null}"#.utf8))
        #expect(none.message == nil)
    }

    @Test func refusesAnUnsignedFile() {
        let file = Data(#"{"kind":"sheprd-announcements","version":1,"serial":1,"expires":99999999999,"messages":[]}"#.utf8)
        #expect(throws: FleetLogError.call) {
            try Announcement.current(file, openpgp: nil, ed25519: Data(repeating: 7, count: 64), now: 10,
                                     memory: AnnouncementMemory(), version: "1.0")
        }
    }
}
