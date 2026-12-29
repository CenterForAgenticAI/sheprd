import Testing
@testable import SheprdRemoteCore

/// A chat named after its latest prompt is told apart from one with its own name.
struct ChatTitleTests {
    private let prompt = "The top iOS now shows similar text,\nis this because we rename tabs automatically now?"

    @Test func aTitleCutFromThePromptRepeatsIt() {
        #expect(ChatTitle.repeats("The top iOS now shows similar text, is…", prompt: prompt))
        #expect(ChatTitle.repeats("The top iOS now shows simi\u{2026}", prompt: prompt))
    }

    @Test func aWholeShortPromptRepeatsIt() {
        #expect(ChatTitle.repeats("Fix the build", prompt: "  Fix the\tbuild "))
    }

    @Test func aTitleOfItsOwnDoesNotRepeatIt() {
        #expect(!ChatTitle.repeats("iOS title ribbon", prompt: prompt))
        #expect(!ChatTitle.repeats("Claude", prompt: prompt))
        #expect(!ChatTitle.repeats("", prompt: prompt))
        #expect(!ChatTitle.repeats("\u{2026}", prompt: prompt))
    }

    private let first = ChatTitle.Prompt(id: 1, line: "Let plugins replace\nthe navigation", full: "Let plugins replace\nthe navigation")
    private let latest = ChatTitle.Prompt(id: 9, line: "Fix CI", full: "Fix CI")

    @Test func theFirstPromptNamesAChatTitledByItsLatest() throws {
        let ribbon = try #require(ChatTitle.ribbon(title: "Fix CI", first: first, latest: latest))
        #expect(ribbon.title == "Let plugins replace the navigation")
        #expect(ribbon.namesFirst)
        #expect(ribbon.first == first)
    }

    @Test func aNameOfItsOwnStaysOverBothPrompts() throws {
        let ribbon = try #require(ChatTitle.ribbon(title: "layout plugins", first: first, latest: latest))
        #expect(ribbon.title == "layout plugins")
        #expect(!ribbon.namesFirst)
        #expect(ribbon.first == first)
    }

    @Test func aChatOfOnePromptOrAnUnknownFirstKeepsItsTitle() throws {
        for known in [latest, nil] {
            let ribbon = try #require(ChatTitle.ribbon(title: "Fix CI", first: known, latest: latest))
            #expect(ribbon.title == "Fix CI")
            #expect(ribbon.first == nil)
            #expect(ChatTitle.ribbon(title: "layout plugins", first: known, latest: latest) == nil)
        }
        #expect(ChatTitle.ribbon(title: "layout plugins", first: first, latest: nil) == nil)
    }

    @Test func onlyAWholeTranscriptKnowsItsFirstPrompt() {
        var live = Transcript(agent: "Agent")
        live.entries = [
            Entry(id: 1, kind: .agent(text: "Hello.")),
            Entry(id: 2, kind: .user(text: "Fix it", files: 0)),
            Entry(id: 3, kind: .user(text: "Test it", files: 0)),
        ]
        #expect(FirstPrompt(of: live) == FirstPrompt(id: 2, text: "Fix it"))
        live.truncated = true
        #expect(FirstPrompt(of: live) == nil)
    }
}
