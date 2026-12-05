import Foundation
import Testing
@testable import SheprdRemoteCore

/// A T3 Code thread opened as a chat runs in a Herdr 2 or tmux pane; its
/// transcript names the service, which the session sheet shows with the
/// backend, and a service this app does not know never fails the decode.
struct TranscriptServiceTests {
    private func decode(_ json: String) throws -> Transcript {
        try JSONDecoder().decode(Transcript.self, from: Data(json.utf8))
    }

    @Test func aT3CodeChatSaysSoBesideItsBackend() throws {
        let transcript = try decode(#"{"agent":"Codex","service":"t3_code"}"#)
        #expect(transcript.service == .t3Code)
        #expect(transcript.runsOn(backend: "Herdr 2") == "T3 Code on Herdr 2")
        #expect(transcript.runsOn(backend: nil) == "T3 Code")
    }

    @Test func olderAndUnknownServicesShowTheBackendAlone() throws {
        let older = try decode(#"{"agent":"Claude"}"#)
        #expect(older.service == nil)
        #expect(older.runsOn(backend: "tmux") == "tmux")
        #expect(older.runsOn(backend: nil) == nil)
        let future = try decode(#"{"agent":"Claude","service":"future"}"#)
        #expect(future.service == .other("future"))
        #expect(future.runsOn(backend: "Herdr 2") == "Herdr 2")
    }

    @Test func theServiceRoundTrips() throws {
        var transcript = Transcript(agent: "Codex")
        transcript.service = .t3Code
        let again = try decode(String(decoding: JSONEncoder().encode(transcript), as: UTF8.self))
        #expect(again.service == .t3Code)
    }
}
