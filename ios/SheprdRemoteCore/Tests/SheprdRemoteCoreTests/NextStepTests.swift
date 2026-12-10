import Testing
@testable import SheprdRemoteCore

/// The agent's suggested next message (`::next`): read like the
/// computer's `push/directives.rs` `next_step`, never shown, and offered
/// above the composer only once the turn is over.
@Suite struct NextStepTests {
    private func next(_ text: String) -> String? {
        let parsed = AgentMessage.parse(text).next
        // The quick scan the composer uses agrees with the full parse.
        #expect(AgentMessage.nextStep(in: text) == parsed, "\(text)")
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

    @Test func theLastOneWins() {
        #expect(next("::next First\nText\n::next Second") == "Second")
        // One with no text, or too long, suggests nothing and leaves the last that did.
        #expect(next("::next First\n::next") == "First")
        #expect(next("::next First\n::next " + String(repeating: "x", count: 201)) == "First")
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

    private let asked = Entry(id: 1, kind: .user(text: "Fix it", files: 0))
    private let answered = Entry(id: 2, kind: .agent(text: "Fixed.\n::next Commit and open a PR"))

    @Test func theLastAnswersSuggestionIsOfferedOnceTheTurnIsOver() {
        let transcript = finished([asked, answered, Entry(id: 3, kind: .thought(text: "…"))])
        #expect(NextStep.offer(in: transcript) == NextStep.Offer(entry: 2, text: "Commit and open a PR"))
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
        #expect(NextStep.offer(in: again, dismissed: 2) == NextStep.Offer(entry: 4, text: "Merge the PR"))
    }
}
