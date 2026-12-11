import Foundation
import Testing
@testable import SheprdRemoteCore

/// What a chat's row says of where it stands, from the summary its computer
/// sends.
struct ChatStatusLineTests {
    static let now = Date(timeIntervalSince1970: 1_800_000_000)

    /// A chat row as a computer sends it: `status` is Herdr's, `state` the
    /// transcript's, and `more` any further fields of its summary.
    func chat(_ status: String = "idle", state: String = #"{"state":"idle"}"#, standing: String? = nil, unread: Bool = false, _ more: String = "") throws -> Home.ChatRow {
        let standing = standing.map { #","standing":\#($0)"# } ?? ""
        let json = #"""
        {"pane": "p", "tab": "t", "title": "Chat", "agent": "claude", "status": "\#(status)"\#(unread ? #","unread":true"# : ""),
         "summary": {"connected": true, "status": \#(state), "questions": 0\#(standing)\#(more)}}
        """#
        return try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8))
    }

    static let started = UInt64((now.timeIntervalSince1970 - 252) * 1000)
    static let question = #","question":{"id":3,"title":"Publish?","options":[{"id":"a","kind":"allow_once","name":"Allow"}]}"#

    @Test func aRunningTurnCountsUp() throws {
        let line = ChatStatusLine.of(try chat("working", state: #"{"state":"working"}"#, standing: #""working""#, #","turn_started_ms":\#(Self.started)"#))
        #expect(line.glyph == .working)
        #expect(line.text(at: Self.now) == "Working · 4m 12s")
        #expect(line.text(at: Self.now.addingTimeInterval(1)) == "Working · 4m 13s")
        #expect(line.spokenWords == "Working")
        #expect(line.tone == .working)
        #expect(line.rail == .working)
        #expect(!line.dashedRail)
        #expect(line.carriesTime)
        #expect(line.action == nil)
        // No start time: the word alone, which leaves the row its own time.
        let untimed = ChatStatusLine.of(try chat("working", state: #"{"state":"working"}"#, standing: #""working""#), lastAnswer: Self.now)
        #expect(untimed.text(at: Self.now) == "Working")
        #expect(!untimed.carriesTime)
    }

    @Test func aQuestionAsksUntilAnswered() throws {
        let asking = try chat("blocked", state: #"{"state":"working"}"#, standing: #""asking""#, Self.question)
        let line = ChatStatusLine.of(asking, lastAnswer: Self.now)
        #expect(line.text(at: Self.now) == "Question · needs an answer")
        #expect(line.spokenWords == "Question, needs an answer")
        #expect(line.glyph == .blocked)
        #expect(line.rail == .blocked)
        #expect(!line.carriesTime)
        #expect(ChatStatusLine.of(asking, answered: true).glyph == .working)
    }

    @Test func aSignInOffersToOpenTheChat() throws {
        let line = ChatStatusLine.of(try chat("blocked", state: #"{"state":"exited","message":"no account","restarts":true}"#, standing: #""sign_in""#))
        #expect(line.words == "Sign in to continue")
        #expect(line.glyph == .blocked)
        #expect(line.rail == .blocked)
        #expect(line.action == .signIn)
        #expect(line.action?.title == "Sign in")
    }

    @Test func aFailureSaysWhyAndRestartsOnlyWhenItCan() throws {
        let state = #"{"state":"failed","message":"the agent\n  stopped answering","restarts":true}"#
        let failed = try chat("blocked", state: state, standing: #""failed""#)
        let line = ChatStatusLine.of(failed)
        #expect(line.words == "Failed · the agent stopped answering")
        #expect(line.glyph == .failed)
        #expect(line.rail == .blocked)
        #expect(line.action == .restart)
        #expect(line.action?.isEnabled == true)
        let restarting = ChatStatusLine.of(failed, restarting: true)
        #expect(restarting.action == .restarting)
        #expect(restarting.action?.isEnabled == false)
        #expect(restarting.action?.title == "Restarting…")

        let silent = ChatStatusLine.of(try chat("blocked", state: #"{"state":"failed","message":" \n "}"#, standing: #""failed""#), restarting: true)
        #expect(silent.words == "Failed")
        #expect(silent.action == nil)
        let long = String(repeating: "word ", count: 500)
        let cut = ChatStatusLine.of(try chat("blocked", state: #"{"state":"failed","message":"\#(long)"}"#))
        #expect(cut.words.count <= "Failed · ".count + 200)
    }

    @Test func backgroundWorkDashesTheRailUnlessUnread() throws {
        let one = ChatStatusLine.of(try chat("working", standing: #""idle""#, #","running":1"#), lastAnswer: Self.now)
        #expect(one.text(at: Self.now) == "Idle · 1 still running")
        #expect(one.glyph == .background)
        #expect(one.tone == nil)
        #expect(one.rail == .working)
        #expect(one.dashedRail)
        #expect(!one.carriesTime)
        #expect(ChatStatusLine.of(try chat(standing: #""idle""#, #","running":3"#)).words == "Idle · 3 still running")

        let unread = ChatStatusLine.of(try chat("working", standing: #""idle""#, unread: true, #","running":1"#))
        #expect(unread.words == "Finished · 1 still running")
        #expect(unread.glyph == .finished)
        #expect(unread.tone == .done)
        #expect(unread.rail == .done)
        #expect(!unread.dashedRail)
        // A turn outweighs what runs beside it.
        #expect(ChatStatusLine.of(try chat("working", state: #"{"state":"working"}"#, standing: #""working""#, #","running":1"#)).glyph == .working)
    }

    @Test func aFinishedChatSaysWhen() throws {
        let ago = Self.now.addingTimeInterval(-200)
        for finished in [try chat(standing: #""idle""#, unread: true), try chat("done", standing: #""idle""#)] {
            let line = ChatStatusLine.of(finished, lastAnswer: ago)
            #expect(line.text(at: Self.now) == "Finished 3m ago")
            #expect(line.glyph == .finished)
            #expect(line.tone == .done)
            #expect(line.rail == .done)
            #expect(line.carriesTime)
            #expect(ChatStatusLine.of(finished).text(at: Self.now) == "Finished")
            #expect(ChatStatusLine.of(finished, lastAnswer: Self.now).text(at: Self.now) == "Finished just now")
        }
    }

    @Test func startingHasNoRail() throws {
        let line = ChatStatusLine.of(try chat("unknown", state: #"{"state":"starting"}"#, standing: #""starting""#))
        #expect(line.words == "Starting…")
        #expect(line.glyph == .starting)
        #expect(line.rail == nil)
    }

    @Test func anIdleOrExitedChatRests() throws {
        let ago = Self.now.addingTimeInterval(-7300)
        let exited = #"{"state":"exited","message":"bye","restarts":true}"#
        for resting in [try chat(standing: #""idle""#), try chat(state: exited, standing: #""exited""#)] {
            let line = ChatStatusLine.of(resting, lastAnswer: ago)
            #expect(line.text(at: Self.now) == "Idle · 2h ago")
            #expect(line.glyph == .idle)
            #expect(line.tone == nil)
            #expect(line.rail == nil)
            #expect(line.action == nil)
            #expect(ChatStatusLine.of(resting).text(at: Self.now) == "Idle")
        }
        #expect(ChatStatusLine.of(try chat("done", state: exited, standing: #""exited""#)).glyph == .finished)
    }

    @Test func timesReadShort() {
        #expect(ChatStatusLine.elapsed(-3) == "0s")
        #expect(ChatStatusLine.elapsed(42) == "42s")
        #expect(ChatStatusLine.elapsed(3723) == "1h 2m")
        #expect(ChatStatusLine.ago(-3) == "just now")
        #expect(ChatStatusLine.ago(59) == "just now")
        #expect(ChatStatusLine.ago(5 * 86400) == "5d ago")
    }

    @Test func anOlderComputersStatusTells() throws {
        let glyph = { (chat: Home.ChatRow) in ChatStatusLine.of(chat).glyph }
        #expect(glyph(try chat("working", state: #"{"state":"working"}"#)) == .working)
        #expect(glyph(try chat("working")) == .working)
        #expect(glyph(try chat("blocked", state: #"{"state":"working"}"#, Self.question)) == .blocked)
        #expect(glyph(try chat("idle", state: #"{"state":"failed","message":"no"}"#)) == .failed)
        #expect(glyph(try chat("unknown", state: #"{"state":"starting"}"#)) == .starting)
        #expect(glyph(try chat("working", #","running":2"#)) == .background)
        #expect(glyph(try chat("done")) == .finished)
        #expect(glyph(try chat(state: #"{"state":"exited","message":""}"#)) == .idle)
        // Needing the person for a reason it does not send.
        #expect(ChatStatusLine.of(try chat("blocked")).words == "Needs you")
    }

    /// A linked chat whose transcript has not arrived reads as starting.
    @Test func aChatStillArrivingGoesByItsPane() throws {
        for status in ["idle", "working"] {
            var blank = try chat(status, state: #"{"state":"starting"}"#, standing: #""starting""#)
            #expect(ChatStatusLine.of(blank).glyph == .starting)
            blank.summary?.connected = false
            #expect(ChatStatusLine.of(blank).glyph.rawValue == status)
        }
    }

    @Test func aChatNotLinkedYetGoesByItsPane() throws {
        let glyph = { (status: String) in
            let json = #"{"pane":"p","tab":"t","title":"","status":"\#(status)"}"#
            return ChatStatusLine.of(try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8))).glyph
        }
        #expect(try glyph("working") == .working)
        #expect(try glyph("blocked") == .blocked)
        #expect(try glyph("done") == .finished)
        #expect(try glyph("idle") == .idle)
        #expect(try glyph("unknown") == .starting)
    }

    @Test func aStandingFromANewerComputerFallsBack() throws {
        for standing in [#""napping""#, "7", "null"] {
            let odd = try chat("working", state: #"{"state":"working"}"#, standing: standing)
            #expect(ChatStatusLine.of(odd).glyph == .working, "\(standing)")
        }
        #expect(try chat(standing: #""napping""#).summary?.standing == .other)
        #expect(try chat().summary?.standing == nil)
        #expect(try chat(standing: #""sign_in""#).summary?.standing == .signIn)
    }

    @Test func statusCarriesWhetherItRestarts() throws {
        let decode = { (json: String) in try JSONDecoder().decode(Status.self, from: Data(json.utf8)) }
        #expect(try decode(#"{"state":"failed","message":"x"}"#) == .failed(message: "x"))
        #expect(try !decode(#"{"state":"failed","message":"x"}"#).restarts)
        for status in [Status.failed(message: "x", restarts: true), .exited(message: "y", restarts: true), .failed(message: "z")] {
            #expect(try JSONDecoder().decode(Status.self, from: JSONEncoder().encode(status)) == status)
        }
    }

    @Test func aRestartIsSentAndShownUntilTheAgentRuns() throws {
        let sent = try JSONDecoder().decode([String: String].self, from: JSONEncoder().encode(ChatCommand.restart))
        #expect(sent == ["command": "restart"])
        #expect(ChatCommand.restart.isTracked)
        let restart = try #require(Expected(.restart))
        var transcript = Transcript(agent: "Claude")
        transcript.status = .failed(message: "x", restarts: true)
        #expect(!restart.shown(in: transcript))
        restart.apply(to: &transcript)
        #expect(transcript.status == .starting)
        #expect(restart.shown(in: transcript))
        #expect(!restart.shown(in: try chat(state: #"{"state":"failed","message":"x","restarts":true}"#).summary))
        #expect(restart.shown(in: try chat(state: #"{"state":"starting"}"#).summary))
        let unsummarized: Home.Summary? = nil
        #expect(!restart.shown(in: unsummarized))
        #expect(!Expected.answer(3).shown(in: try chat("blocked", Self.question).summary))
        #expect(Expected.answer(3).shown(in: try chat().summary))
    }
}
