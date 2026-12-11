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

    @Test func keepsTheSixtyFourMostRecentlyClosedIds() {
        var memory = AnnouncementMemory()
        for index in 0..<70 { memory.dismiss("m\(index)") }
        #expect(memory.dismissed.count == AnnouncementMemory.dismissedCap)
        #expect(memory.dismissed.first == "m6")
        #expect(memory.dismissed.last == "m69")
        // Closing one again makes it the most recent, without a duplicate.
        memory.dismiss("m6")
        #expect(memory.dismissed.count == 64)
        #expect(memory.dismissed.last == "m6")
        #expect(memory.dismissed.first == "m7")
        // A saved list longer than the cap keeps its newest.
        let loaded = AnnouncementMemory(kept: 1, dismissed: (0..<80).map { "x\($0)" })
        #expect(loaded.dismissed.count == 64)
        #expect(loaded.dismissed.first == "x16")
    }

    @Test func undoReopensOnlyThatId() {
        var memory = AnnouncementMemory(kept: 2)
        memory.dismiss("a")
        memory.dismiss("b")
        memory.undo("a")
        #expect(memory.dismissed == ["b"])
        #expect(memory.kept == 2)
        memory.undo("missing")
        #expect(memory.dismissed == ["b"])
    }

    @Test func memoryRoundTripsThroughJSON() throws {
        var memory = AnnouncementMemory()
        memory.accept(serial: 7)
        memory.dismiss("a")
        let data = try JSONEncoder().encode(memory)
        #expect(try JSONDecoder().decode(AnnouncementMemory.self, from: data) == memory)
    }

    @Test func buildsTheRequestTheFFIExpects() throws {
        var memory = AnnouncementMemory()
        memory.accept(serial: 4)
        memory.dismiss("old")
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
        #expect(object["dismissed"] as? [String] == ["old"])
        #expect(Set(object.keys).count == 9)

        let first = Announcement.request(Data(), openpgp: nil, ed25519: nil, now: 0, memory: AnnouncementMemory(), version: "1")
        let fresh = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(first)) as? [String: Any])
        #expect(fresh["kept"] is NSNull)
        #expect(fresh["dismissed"] as? [String] == [])
    }

    @Test func decodesTheAnswer() throws {
        let answer = Data("""
        {"serial":3,"expires":99,"message":{"id":"m","level":"critical","title":"T","body":"",
         "link":{"label":"Read","url":"https://sheprd.org"},"published":1}}
        """.utf8)
        let decoded = try JSONDecoder().decode(Announcement.self, from: answer)
        #expect(decoded.serial == 3)
        #expect(decoded.message?.level == .critical)
        #expect(decoded.message?.link?.label == "Read")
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
