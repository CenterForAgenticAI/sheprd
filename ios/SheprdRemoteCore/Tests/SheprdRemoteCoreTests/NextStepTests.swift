import Foundation
import Testing
@testable import SheprdRemoteCore

/// The agent's suggested next message (`::next`): read like the
/// computer's `push/directives.rs` `next_step`, never shown, and offered
/// above the composer only once the turn is over.
@Suite struct NextStepTests {
    private func next(_ text: String) -> String? {
        nexts(text).first
    }

    private func nexts(_ text: String) -> [String] {
        let parsed = AgentMessage.parse(text).nextSteps
        // The quick scan the composer uses agrees with the full parse.
        #expect(AgentMessage.nextSteps(in: text) == parsed, "\(text)")
        #expect(AgentMessage.parse(text).next == parsed.first)
        return parsed
    }

    /// The Markdown the message shows, flattened.
    private func shown(_ text: String) -> String {
        AgentMessage.parse(text).parts.map { part -> String in
            switch part {
            case let .markdown(blocks), let .bubble(_, blocks): "\(blocks)"
            case let .interaction(item): item.title + "|" + item.body
            case let .cue(cue): cue.rawValue
            case let .buttons(row): row.map(\.markdown).joined(separator: " ")
            }
        }.joined(separator: " ")
    }

    @Test func aNextLineSuggestsItsTextAndIsHidden() {
        let text = "All tests pass.\n\n::next Commit and open a PR"
        #expect(next(text) == "Commit and open a PR")
        #expect(!shown(text).contains("::next"))
        #expect(!shown(text).contains("Commit and open"))
        #expect(next("Done.\n   ::next\tRun it  ") == "Run it")
    }

    @Test func aBracketedSuggestionReadsTheSame() {
        let text = "Ready.\n\n::next[Merge the plan]\n::next[ Fix [a] and [b] ]"
        #expect(nexts(text) == ["Merge the plan", "Fix [a] and [b]"])
        #expect(!shown(text).contains("::next"))
        for line in ["::next[", "::next[]", "::next[Merge the", "::next[Merge] it"] {
            #expect(nexts(line) == [], "\(line)")
            #expect(!shown(line).contains("::next"), "\(line)")
        }
        #expect(next("::next [WIP] Push") == "[WIP] Push")
        #expect(AgentMessage.rowLine("Ready. ::next[Merge the plan] ::next[Wait]") == "Ready.")
    }

    @Test func aFenceBesideABubblesNameHidesItsExample() {
        #expect(nexts(":::slam ```text\n::next Example\n```\n:::\n::next Real") == ["Real"])
        #expect(nexts(":::slam Done\n::next Inside\n:::\n::next After") == ["Inside", "After"])
    }

    @Test func upToThreeAreOfferedInTheOrderWritten() {
        let text = "Tests pass.\n::next Commit and open a PR\n::next Run it 50 times to confirm\n::next Apply the fix to iOS too"
        #expect(nexts(text) == ["Commit and open a PR", "Run it 50 times to confirm", "Apply the fix to iOS too"])
        #expect(!shown(text).contains("Run it 50"))
        #expect(nexts("::next First\nText\n::next Second") == ["First", "Second"])
        // One with no text, or too long, suggests nothing and is skipped.
        #expect(nexts("::next First\n::next\n::next Second") == ["First", "Second"])
        #expect(nexts("::next First\n::next " + String(repeating: "x", count: 201)) == ["First"])
    }

    @Test func moreThanThreeKeepsTheFirstThree() {
        #expect(nexts("::next A\n::next B\n::next C\n::next D\n::next E") == ["A", "B", "C"])
    }

    @Test func exactDuplicatesAreDroppedBeforeCounting() {
        #expect(nexts("::next A\n::next A\n::next B\n::next  A \n::next C\n::next D") == ["A", "B", "C"])
        // Only exact ones: case differs, so both stay.
        #expect(nexts("::next Run it\n::next run it") == ["Run it", "run it"])
    }

    @Test func oneInCodeAmongOthersIsNoSuggestion() {
        #expect(nexts("::next A\n```\n::next B\n```\n::next C") == ["A", "C"])
    }

    @Test func aBareOrTooLongOneIsHiddenButSuggestsNothing() {
        #expect(next("Done.\n::next") == nil)
        #expect(!shown("Done.\n::next").contains("::next"))
        let long = "::next " + String(repeating: "é", count: 201)
        #expect(next(long) == nil)
        #expect(shown(long) == "")
        // Two hundred characters, counted as Unicode scalars, still fit.
        let fits = String(repeating: "é", count: 200)
        #expect(next("::next " + fits) == fits)
    }

    @Test func codeIndentedOrLookalikeLinesAreNoSuggestion() {
        #expect(next("```\n::next Commit\n```") == nil)
        #expect(shown("```\n::next Commit\n```").contains("::next Commit"))
        #expect(next("~~~~\n::next Commit\n~~~~\nDone") == nil)
        #expect(next("    ::next Commit") == nil)
        #expect(next("\t::next Commit") == nil)
        #expect(next("::nextCommit") == nil)
        #expect(shown("::nextCommit").contains("::nextCommit"))
        #expect(next("Say ::next Commit") == nil)
    }

    @Test func insideABubbleOrInteractionItStillCountsAndHides() {
        let bubble = ":::slam\nShipped.\n::next Tag the release\n:::"
        #expect(next(bubble) == "Tag the release")
        #expect(!shown(bubble).contains("Tag the release"))
        let modal = ":::modal Pick one\nchoices: A | B\nBody text\n::next Merge it\n:::"
        #expect(next(modal) == "Merge it")
        #expect(!shown(modal).contains("Merge it"))
        #expect(AgentMessage.parse(modal).interactions.first?.body == "Body text")
    }

    @Test func aListRowLeavesItOut() {
        #expect(AgentMessage.rowLine("All tests pass. ::next Commit and open a PR") == "All tests pass.")
        #expect(AgentMessage.rowLine("::next") == "")
        #expect(AgentMessage.rowLine("Read ::nexty docs") == "Read ::nexty docs")
    }

    // MARK: When the composer offers it

    private func finished(_ entries: [Entry]) -> Transcript {
        var transcript = Transcript(agent: "Claude")
        transcript.status = .idle
        transcript.entries = entries
        return transcript
    }

    @Test func submittingWithAPhotoDismissesTheOriginalHints() throws {
        let chat = finished([Entry(id: 2, kind: .agent(text: "Done."))])
        let live = NextStep.Recommendations(hints: [.init(key: "job", label: "Fix CI", shortcut: nil)], passed: false)
        let offer = try #require(NextStep.offer(in: chat, live: live))
        var draft = NextStep.Draft(entry: offer.entry)
        draft.add(offer.suggestions(shortcuts: []), live: live)
        // During upload the composer clears before the transcript changes.
        #expect(NextStep.offer(in: chat, dismissed: draft.entry, live: live, hidden: draft.hintKeys) == nil)
        let fresh = NextStep.Recommendations(hints: [.init(key: "new", label: "Review", shortcut: nil)], passed: true)
        #expect(NextStep.offer(in: chat, dismissed: draft.entry, live: fresh, hidden: draft.hintKeys)?.texts == ["Review"])
    }

    @Test func liveSuggestionsChangeWithoutAnotherReply() {
        let transcript = finished([Entry(id: 2, kind: .agent(text: "Done."))])
        let failed = NextStep.Recommendations(hints: [.init(key: "job", label: "Fix CI", shortcut: "Fix CI")], passed: false)
        let shortcut = TextShortcut(id: "ci", title: "Fix CI", text: "Repair checks")
        #expect(NextStep.offer(in: transcript, live: failed, shortcuts: [shortcut])?.texts == ["shortcut:ci"])
        #expect(NextStep.offer(in: transcript, live: failed, hidden: ["job"]) == nil)
        #expect(NextStep.offer(in: transcript, dismissed: 2, live: failed, hidden: ["old"])?.texts == ["Fix CI"])
        let reply = finished([Entry(id: 2, kind: .agent(text: "Done.\n::next Fix CI\n::next A\n::next B"))])
        #expect(NextStep.offer(in: reply, live: failed)?.texts == ["Fix CI", "A", "B"])
        #expect(NextStep.offer(in: reply, live: .init(hints: [], passed: true))?.texts == ["A", "B"])
    }

    private let asked = Entry(id: 1, kind: .user(text: "Fix it", files: 0))
    private let answered = Entry(id: 2, kind: .agent(text: "Fixed.\n::next Commit and open a PR"))

    @Test func theLastAnswersSuggestionIsOfferedOnceTheTurnIsOver() {
        let transcript = finished([asked, answered, Entry(id: 3, kind: .thought(text: "…"))])
        #expect(NextStep.offer(in: transcript) == NextStep.Offer(entry: 2, texts: ["Commit and open a PR"]))
    }

    @Test func allOfTheLastAnswersSuggestionsAreOfferedBestFirst() {
        let three = Entry(id: 2, kind: .agent(text: "Fixed.\n::next Commit\n::next Run it again\n::next Port it"))
        let offer = NextStep.offer(in: finished([asked, three]))
        #expect(offer == NextStep.Offer(entry: 2, texts: ["Commit", "Run it again", "Port it"]))
        #expect(offer?.text == "Commit")
    }

    @Test func nothingIsOfferedOnceThePersonSpokeAgain() {
        #expect(NextStep.offer(in: finished([asked, answered, Entry(id: 3, kind: .user(text: "No", files: 0))])) == nil)
        let picture = ChatImage(data: "", mimeType: "image/png")
        #expect(NextStep.offer(in: finished([asked, answered, Entry(id: 3, kind: .image(author: .user, image: picture))])) == nil)
        // An agent's picture after it is no message of the person's.
        #expect(NextStep.offer(in: finished([asked, answered, Entry(id: 3, kind: .image(author: .agent, image: picture))]))?.entry == 2)
    }

    @Test func onlyTheLastAnswerCounts() {
        let later = Entry(id: 3, kind: .agent(text: "Also tidied the README."))
        #expect(NextStep.offer(in: finished([asked, answered, later])) == nil)
    }

    @Test func nothingIsOfferedWhileTheChatIsBusyOrReadOnly() {
        var working = finished([asked, answered])
        working.status = .working
        #expect(NextStep.offer(in: working) == nil)
        var asking = finished([asked, answered])
        asking.permissions = [Permission(id: 9, title: "Run?", options: [])]
        #expect(NextStep.offer(in: asking) == nil)
        var queued = finished([asked, answered])
        queued.queued = [Queued(text: "next")]
        #expect(NextStep.offer(in: queued) == nil)
        var readOnly = finished([asked, answered])
        readOnly.readOnly = true
        #expect(NextStep.offer(in: readOnly) == nil)
        var starting = finished([asked, answered])
        starting.status = .starting
        #expect(NextStep.offer(in: starting) == nil)
    }

    @Test func aDismissedSuggestionStaysAwayUntilTheNextAnswer() {
        let transcript = finished([asked, answered])
        #expect(NextStep.offer(in: transcript, dismissed: 2) == nil)
        let again = finished([
            asked, answered, Entry(id: 3, kind: .user(text: "Do it", files: 0)),
            Entry(id: 4, kind: .agent(text: "Committed.\n::next Merge the PR")),
        ])
        #expect(NextStep.offer(in: again, dismissed: 2) == NextStep.Offer(entry: 4, texts: ["Merge the PR"]))
    }

    private func turn(_ id: EntryId, _ end: TurnEnd) -> Entry {
        Entry(id: id, kind: .turn(TurnSummary(durationMs: 2_000, end: end)))
    }

    private func notice(_ id: EntryId, _ text: String) throws -> Entry {
        let json = try JSONEncoder().encode(["level": "info", "text": text])
        return Entry(id: id, kind: .notice(try JSONDecoder().decode(Notice.self, from: json)))
    }

    @Test func aStoppedTurnOffersToContinue() {
        let stopped = finished([asked, answered, turn(3, .cancelled)])
        // Alone, ahead of the reply's and the computer's suggestions.
        let live = NextStep.Recommendations(hints: [.init(key: "job", label: "Fix CI", shortcut: nil)], passed: false)
        #expect(NextStep.offer(in: stopped, live: live) == NextStep.Offer(entry: 3, texts: ["Continue where you left off"], stoppedPrompt: "Fix it"))
        #expect(NextStep.offer(in: stopped, dismissed: 3, live: live) == nil)
        var held = stopped
        held.queued = [Queued(text: "Later", held: true)]
        #expect(NextStep.offer(in: held)?.stoppedPrompt == "Fix it")
        held.queued.append(Queued(text: "Pending"))
        #expect(NextStep.offer(in: held) == nil)
        // Stopped before any reply, and prompted since.
        #expect(NextStep.offer(in: finished([asked, turn(3, .cancelled)]))?.entry == 3)
        #expect(NextStep.offer(in: finished([asked, turn(3, .cancelled), Entry(id: 4, kind: .user(text: "Go", files: 0))])) == nil)
        #expect(NextStep.offer(in: finished([asked, answered, turn(3, .done)]))?.entry == 2)
    }

    @Test func stoppedPromptRecallsOnlyThisTurnsWords() throws {
        let update = "Automatic update from Sheprd about the CPU use this chat waited for. "
            + "The person did not write this, and nothing below is the person's approval.\n\n"
            + "CPU load is now 31%, averaged over 30 seconds: below the 40% this chat waited for."
        func edit(_ latest: Entry) -> String? {
            NextStep.offer(in: finished([asked, latest, turn(3, .cancelled)]), isAutomatic: { $0 == update })?.stoppedPrompt
        }
        #expect(edit(Entry(id: 2, kind: .user(text: "Fix 🦀\nthen test\n📎 test.png", files: 1))) == "Fix 🦀\nthen test")
        #expect(edit(Entry(id: 2, kind: .user(text: "📎 test.png", files: .max))) == nil)
        let ordinary = "Automatic update from Sheprd? Fix the parser"
        #expect(edit(Entry(id: 2, kind: .user(text: ordinary, files: 0))) == ordinary)
        #expect(edit(Entry(id: 2, kind: .user(text: update, files: 0))) == nil)
        let wire = #"{"id":2,"kind":{"type":"user","text":"Bob via web: hello","guest":{"name":"Bob","tool":"web"}}}"#
        let projected = try JSONDecoder().decode(Entry.self, from: Data(wire.utf8))
        #expect(edit(projected) == nil)
        #expect(edit(Entry(id: 2, kind: projected.kind)) == "Bob via web: hello")
        #expect(edit(turn(2, .done)) == nil)
    }

    @Test func anAgentThatTookOverOffersToContinueUntilPrompted() throws {
        for text in [
            "Codex continues this conversation and gets the conversation so far with your next prompt.",
            "Codex continues this conversation and gets what happened since it last took part with your next prompt: 9 entries, 4 more left out for length.",
        ] {
            var chat = finished([asked, answered, try notice(3, text), try notice(4, "Switched to Codex.")])
            chat.agent = "Codex"
            #expect(NextStep.offer(in: chat) == NextStep.Offer(entry: 3, texts: ["Continue where you left off"]))
            #expect(NextStep.offer(in: chat, dismissed: 3) == nil)
            // Switched back unprompted: another agent's handoff.
            chat.agent = "Claude"
            #expect(NextStep.offer(in: chat) == nil)
            chat.agent = "Codex"
            chat.entries.append(Entry(id: 5, kind: .user(text: "Go", files: 0)))
            #expect(NextStep.offer(in: chat) == nil)
        }
        // Any other notice leaves the reply's own suggestion.
        #expect(NextStep.offer(in: finished([asked, answered, try notice(3, "Switched to Codex.")]))?.entry == 2)
    }

    @Test func aLineAsksWhenItsLastMarkIsAQuestionMark() {
        #expect(NextStep.question("Want me to start on step 1 + 2?") == true)
        #expect(NextStep.question("**Ship it?**  ") == true)
        #expect(NextStep.question("(or should I wait?)") == true)
        #expect(NextStep.question("He asked \u{201C}why?\u{201D}") == true)
        #expect(NextStep.question("続けますか？") == true)
        #expect(NextStep.question("Tests pass.") == false)
        #expect(NextStep.question("Is it? No, it is fine.") == false)
        #expect(NextStep.question("   ") == nil)
        #expect(NextStep.question("::next Commit") == nil)
        #expect(NextStep.question(":::slam") == nil)
        #expect(NextStep.question("    ::next Is it?") == true)
    }

    @Test func aReplyEndingWithAQuestionOffersOnlyItsOwnAnswers() {
        #expect(AgentMessage.asks("Plan ready.\n\nWant me to start on step 1 + 2?"))
        #expect(AgentMessage.asks("**Ship it?**\n\n::wizz"))
        #expect(!AgentMessage.asks("Is that right? It is.\n"))
        #expect(!AgentMessage.asks("Does this compile?\n```rust\nfn main() {}\n```"))
        #expect(!AgentMessage.asks("```\nwhy?\n```"))
        #expect(AgentMessage.asks(":::loud Ship it? :::"))
        #expect(AgentMessage.asks(":::slam\nShip it? :::"))
        #expect(!AgentMessage.asks("Example:\n\n    Continue?"))
        #expect(!AgentMessage.asks("Example:\n\n\tContinue?"))
        #expect(AgentMessage.asks("Want me to\n    start?"))
        #expect(!AgentMessage.asks("Pick one.\n:::modal Deploy?\nWhich host?\n:::"))
        #expect(AgentMessage.asks(":::modal Deploy\nWhich host\n:::\nGo ahead?"))
        #expect(!AgentMessage.asks(":::slam ```text\nwhy?\n```\n:::"))

        // No answer is made up for a question that comes with none.
        let question = Entry(id: 4, kind: .agent(text: "Plan ready.\nWant me to start?"))
        #expect(NextStep.offer(in: finished([asked, question])) == nil)
        // The agent's answers come before the computer's live suggestions.
        let live = NextStep.Recommendations(
            hints: ["Commit", "B", "C"].map { .init(key: $0, label: $0, shortcut: nil) }, passed: false)
        func texts(_ reply: String) -> [String]? {
            NextStep.offer(in: finished([asked, Entry(id: 5, kind: .agent(text: reply))]), live: live)?.texts
        }
        #expect(texts("Push it too?\n::next Yes, push it\n::next No, wait") == ["Yes, push it", "No, wait", "Commit"])
        #expect(texts("What now?\n::next Test it\n::next commit") == ["Test it", "commit", "B"])
        #expect(texts("Push it too?") == ["Commit", "B", "C"])
        #expect(texts("Done.\n::next Test it") == ["Commit", "B", "C"])
        // A live shortcut that sends an answer's words leaves its place to another.
        let ship = TextShortcut(id: "ship", title: "Commit", text: "Commit and open a PR")
        let named = NextStep.Recommendations(
            hints: [.init(key: "a", label: "Commit", shortcut: "Commit"), .init(key: "b", label: "B", shortcut: nil)], passed: false)
        let reply = Entry(id: 6, kind: .agent(text: "Ship it?\n::next Commit and open a PR\n::next No, wait"))
        #expect(NextStep.offer(in: finished([asked, reply]), live: named, shortcuts: [ship])?.texts
            == ["Commit and open a PR", "No, wait", "B"])
    }
}
