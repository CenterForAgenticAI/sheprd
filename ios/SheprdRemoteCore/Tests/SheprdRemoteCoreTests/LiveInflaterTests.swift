import Foundation
import Testing
@testable import SheprdRemoteCore

/// `Fixtures/v2/live_deflate.json`, written by the daemon's Rust tests
/// (`native/tests/deflate_fixture.rs`): the frames of one socket opened
/// with `?compress=deflate`, and the messages they inflate to.
struct LiveInflaterTests {
    struct Fixture: Decodable {
        let frames: [String]
        let messages: [String]
    }

    static func fixture() throws -> Fixture {
        try JSONDecoder().decode(Fixture.self, from: WireTests.fixture("live_deflate"))
    }

    @Test func inflatesEachFrameInOrderThroughOneStream() throws {
        let fixture = try Self.fixture()
        #expect(fixture.frames.count == fixture.messages.count)
        let inflater = try LiveInflater()
        for (frame, message) in zip(fixture.frames, fixture.messages) {
            let data = try #require(Data(base64Encoded: frame))
            #expect(try inflater.inflate(data) == Data(message.utf8))
        }
    }

    @Test func inflatedFramesDecodeAsLiveEvents() throws {
        let fixture = try Self.fixture()
        let inflater = try LiveInflater()
        let events = try fixture.frames.map { frame in
            try JSONDecoder().decode(LiveEvent.self, from: inflater.inflate(try #require(Data(base64Encoded: frame))))
        }
        guard case .home = events.first else { Issue.record("not home"); return }
        guard case .home = events[2] else { Issue.record("not home"); return }
    }

    /// A frame out of order breaks the stream, as a lost frame would.
    @Test func aFrameReadOutOfOrderFails() throws {
        let fixture = try Self.fixture()
        let inflater = try LiveInflater()
        let later = try #require(Data(base64Encoded: fixture.frames[2]))
        #expect(throws: LiveInflateError.self) { try inflater.inflate(later) }
    }
}
