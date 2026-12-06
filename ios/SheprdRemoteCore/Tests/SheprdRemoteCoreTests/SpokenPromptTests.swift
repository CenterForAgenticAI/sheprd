import Foundation
@testable import SheprdRemoteCore
import Testing

/// A prompt the person said aloud, and the transcript marking it later.
struct SpokenPromptTests {
    @Test func aSpokenPromptSaysSoInItsOrigin() throws {
        let data = try JSONEncoder().encode(ChatCommand.prompt(text: "hi", spoken: true))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let origin = try #require(json["origin"] as? [String: Any])
        #expect(origin["spoken"] as? Bool == true)
        #expect(origin["suggests"] as? Bool == true)
        #expect(origin["device"] as? String == "phone_app")
    }

    /// Every prompt says the app shows a `::next` suggestion as a button,
    /// typed ones too, which say nothing of being spoken.
    @Test func aTypedPromptsOriginOnlySaysItSuggests() throws {
        let data = try JSONEncoder().encode(ChatCommand.prompt(text: "hi"))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let origin = try #require(json["origin"] as? [String: Any])
        #expect(origin as NSDictionary == ["device": "phone_app", "via": "other", "suggests": true] as NSDictionary)
    }

    /// A Reply from a finished turn's notification goes out the same way.
    @Test func aNotificationReplySaysItSuggests() throws {
        let command = try #require(AlertPresentation.command(action: "reply", permission: nil, text: "ship it"))
        let json = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(command)) as? [String: Any])
        let origin = try #require(json["origin"] as? [String: Any])
        #expect(origin["suggests"] as? Bool == true)
        #expect(origin["spoken"] == nil)
    }

    @Test func theNoteTagMarksAnEntrySpokenAndTheCacheKeepsIt() throws {
        let note = #"<sheprd device=\"phone_app\" paths=\"elsewhere\" spoken=\"yes\" sum=\"0\">\nbody</sheprd>"#
        let json = #"{"id":3,"kind":{"type":"user","text":"hi","note":"\#(note)"}}"#
        let entry = try JSONDecoder().decode(Entry.self, from: Data(json.utf8))
        #expect(entry.spoken)
        let cached = try JSONDecoder().decode(Entry.self, from: JSONEncoder().encode(entry))
        #expect(cached == entry)

        let typed = #"{"id":4,"kind":{"type":"user","text":"hi","note":"<sheprd device=\"phone_app\" sum=\"0\">\nspoken=\"yes\"</sheprd>"}}"#
        #expect(try !JSONDecoder().decode(Entry.self, from: Data(typed.utf8)).spoken)
        let agent = #"{"id":5,"kind":{"type":"agent","text":"ok"}}"#
        #expect(try !JSONDecoder().decode(Entry.self, from: Data(agent.utf8)).spoken)
    }
}
