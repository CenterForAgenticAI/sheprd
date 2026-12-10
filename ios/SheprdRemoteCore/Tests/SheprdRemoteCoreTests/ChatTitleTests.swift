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
}
