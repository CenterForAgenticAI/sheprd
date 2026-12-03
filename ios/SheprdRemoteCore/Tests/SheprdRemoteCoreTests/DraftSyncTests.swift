import Foundation
import Testing
@testable import SheprdRemoteCore

/// The shared draft as `sheprd-chat-protocol`'s `DraftSync` follows it on
/// the desktop (`tests/drafts.rs`).
struct DraftSyncTests {
    private func sent(_ command: ChatCommand?) -> String? {
        guard let command else { return nil }
        guard case let .setDraft(text, _) = command else {
            Issue.record("not a draft: \(command)")
            return nil
        }
        return text
    }

    @Test func aProgramWithoutDraftsIsNeverSentOne() {
        var sync = DraftSync()
        #expect(sync.observe(nil, typed: "typed") == nil)
        #expect(sync.edited("typed") == nil)
        #expect(sync.edited("") == nil)
    }

    @Test func aDraftBegunElsewhereFillsTheComposer() {
        let desk = UUID()
        var sync = DraftSync()
        sync.restored("restored")
        // The shared draft wins over one restored here.
        #expect(sync.observe(Draft(text: "from the desk", editor: desk), typed: "restored") == "from the desk")
        // Taken text is not sent back.
        #expect(sync.edited("from the desk") == nil)
        #expect(sync.observe(Draft(text: "from the desk, more", editor: desk), typed: "from the desk") == "from the desk, more")
        // Sending empties the composer, and that clears the draft.
        #expect(sent(sync.edited("")) == "")
    }

    @Test func aRestoredDraftIsSharedWhenTheProgramHoldsNone() {
        var sync = DraftSync()
        #expect(sync.observe(Draft(), typed: "restored") == nil)
        #expect(sent(sync.edited("restored")) == "restored")
        // An empty composer has nothing to tell an empty program.
        var empty = DraftSync()
        #expect(empty.observe(Draft(), typed: "") == nil)
        #expect(empty.edited("") == nil)
    }

    @Test func ownEditsComingBackChangeNothing() {
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sent(sync.edited("ab")) == "ab")
        #expect(sent(sync.edited("abc")) == "abc")
        // The older echo arrives after the newer edit went out.
        #expect(sync.observe(Draft(text: "ab", editor: sync.editor), typed: "abc") == nil)
        #expect(sync.edited("abc") == nil)
        // And the newer one, then the same draft again.
        #expect(sync.observe(Draft(text: "abc", editor: sync.editor), typed: "abc") == nil)
        #expect(sync.observe(Draft(text: "abc", editor: sync.editor), typed: "abc") == nil)
        #expect(sync.edited("abc") == nil)
    }

    @Test func anotherDraftReplacesTextWithNoEditsWaiting() {
        let desk = UUID()
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sent(sync.edited("mine")) == "mine")
        #expect(sync.observe(Draft(text: "mine", editor: sync.editor), typed: "mine") == nil)
        #expect(sync.observe(Draft(text: "theirs", editor: desk), typed: "mine") == "theirs")
        #expect(sync.synced == "theirs")
        #expect(sync.edited("theirs") == nil)
        // Cleared elsewhere, as sending there does.
        #expect(sync.observe(Draft(text: "", editor: desk), typed: "theirs") == "")
        #expect(sync.edited("") == nil)
    }

    @Test func anEditWaitingToBeSentWins() {
        let other = UUID()
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sent(sync.edited("mine")) == "mine")
        // Typed more here before the other composer's text came.
        #expect(sync.observe(Draft(text: "theirs", editor: other), typed: "mine, more") == nil)
        #expect(sent(sync.edited("mine, more")) == "mine, more")
    }

    @Test func tooLongADraftStaysLocal() {
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sync.edited(String(repeating: "x", count: Draft.maxBytes + 1)) == nil)
        #expect(sent(sync.edited(String(repeating: "x", count: Draft.maxBytes))) != nil)
    }

    /// A draft another device cleared, as sending there does, is newer than
    /// one restored here; a program's first, empty draft, as after it
    /// restarts, is not, and what the composer holds is sent to it.
    @Test func aClearedDraftClearsARestoredOneButANewProgramDoesNot() {
        let desk = UUID()
        var sync = DraftSync()
        sync.restored("kept")
        #expect(sync.observe(Draft(text: "", editor: desk), typed: "kept") == "")
        #expect(sync.edited("") == nil)
        #expect(sync.observe(Draft(text: "typed", editor: desk), typed: "") == "typed")
        #expect(sync.observe(Draft(), typed: "typed") == nil)
        #expect(sync.synced == "")
        #expect(sent(sync.edited("typed")) == "typed")
    }

    /// Words typed while a cached transcript showed, before the program's
    /// draft, are not replaced by it.
    @Test func wordsTypedBeforeTheFirstDraftAreNotReplaced() {
        var sync = DraftSync()
        sync.restored("kept")
        #expect(sync.observe(Draft(text: "from the desk", editor: UUID()), typed: "kept, and more") == nil)
        #expect(sent(sync.edited("kept, and more")) == "kept, and more")
    }

    /// A draft that comes while an edit is on its way waits for it; the
    /// edit coming back still wins over a draft taken meanwhile.
    @Test func anEditOnItsWayIsNotReplacedAndALateOneStillWins() {
        let desk = UUID()
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sent(sync.edited("mine")) == "mine")
        #expect(sync.observe(Draft(text: "theirs", editor: desk), typed: "mine") == nil)
        sync.delivered("mine", reached: true)
        #expect(sync.observe(Draft(text: "theirs", editor: desk), typed: "mine") == "theirs")
        #expect(sync.observe(Draft(text: "mine", editor: sync.editor), typed: "theirs") == "mine")
        #expect(sync.edited("mine") == nil)
    }

    @Test func anEditThatDidNotArriveIsSentAgain() {
        var sync = DraftSync()
        _ = sync.observe(Draft(), typed: "")
        #expect(sent(sync.edited("lost")) == "lost")
        #expect(sync.edited("lost") == nil)
        sync.delivered("lost", reached: false)
        #expect(sent(sync.edited("lost")) == "lost")
    }

    @Test func draftsTravelAsDocumented() throws {
        let editor = Draft.noEditor
        let command = try JSONSerialization.jsonObject(
            with: JSONEncoder().encode(ChatCommand.setDraft(text: "half", editor: editor))
        ) as? NSDictionary
        #expect(command == ["command": "set_draft", "text": "half", "editor": "00000000-0000-0000-0000-000000000000"])
        #expect(!ChatCommand.setDraft(text: "", editor: editor).isTracked)
        #expect(Expected(.setDraft(text: "", editor: editor)) == nil)

        let json = #"{"change":"draft","draft":{"text":"half","editor":"00000000-0000-0000-0000-000000000000"}}"#
        let change = try JSONDecoder().decode(Change.self, from: Data(json.utf8))
        #expect(change == .draft(Draft(text: "half", editor: editor)))
        #expect(try JSONDecoder().decode(Change.self, from: JSONEncoder().encode(change)) == change)

        var transcript = Transcript(agent: "Claude")
        #expect(transcript.draft == nil)
        let bare = try JSONSerialization.jsonObject(with: JSONEncoder().encode(transcript)) as? NSDictionary
        #expect(bare?["draft"] == nil)
        try transcript.apply(change)
        #expect(transcript.draft == Draft(text: "half", editor: editor))
        // Kept in the cached transcript.
        #expect(try JSONDecoder().decode(Transcript.self, from: JSONEncoder().encode(transcript)) == transcript)
        let snapshot = #"{"agent":"Claude","draft":{"text":"","editor":"00000000-0000-0000-0000-000000000000"}}"#
        #expect(try JSONDecoder().decode(Transcript.self, from: Data(snapshot.utf8)).draft == Draft())
    }

    @Test func onlyChatSubscriptionsAskForDrafts() throws {
        func drafts(_ request: LiveRequest) throws -> Any? {
            let object = try JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? NSDictionary
            return object?["drafts"]
        }
        #expect(try drafts(.subscribe(.chat(pane: "p1"), background: true)) as? Bool == true)
        #expect(try drafts(.subscribe(.home)) == nil)
        #expect(try drafts(.subscribe(.term(pane: "p2"))) == nil)
        #expect(try drafts(.unsubscribe(.chat(pane: "p1"))) == nil)
    }
}
