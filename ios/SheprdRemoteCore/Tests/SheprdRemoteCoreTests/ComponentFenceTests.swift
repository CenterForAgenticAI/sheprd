import Testing
@testable import SheprdRemoteCore

@Suite struct ComponentFenceTests {
    @Test func runsOnlyItsOwnFenceUpToItsLimit() {
        #expect(ComponentFence.runs("sheprd-luau", "return 1", closed: true))
        #expect(!ComponentFence.runs("luau", "return 1", closed: true))
        #expect(!ComponentFence.runs(nil, "return 1", closed: true))
        #expect(ComponentFence.runs("sheprd-luau", String(repeating: "x", count: ComponentFence.maxSource), closed: true))
        #expect(!ComponentFence.runs("sheprd-luau", String(repeating: "x", count: ComponentFence.maxSource + 1), closed: true))
    }

    @Test func anAnswerStillBeingWrittenNeverRuns() throws {
        func runs(_ text: String) -> Bool {
            MarkdownBlock.parse(text).contains { block in
                guard case let .code(language, source, closed) = block else { return false }
                return ComponentFence.runs(language, source, closed: closed)
            }
        }
        let message = "Here:\n```sheprd-luau\nlocal a = 1\nreturn a\n```"
        for end in message.indices { #expect(!runs(String(message[..<end]))) }
        #expect(runs(message))
        #expect(runs(message + "\nDone"))
    }

    @Test func aResultReadsAsTheDesktopWritesIt() {
        #expect(ComponentFence.sent(summary: "Merge\n #12", json: nil) == "The component sent a result: \"Merge #12\"")
        #expect(ComponentFence.sent(summary: "", json: #"{"a":1}"#)
            == "The component sent a result\n```json\n{\"a\":1}\n```")
        #expect(ComponentFence.sent(summary: "x", json: "\"```\"").contains("\n````json\n"))
        #expect(ComponentFence.sent(summary: "x", json: String(repeating: "1", count: ComponentFence.maxData + 1))
            .hasSuffix("was left out.)"))
        #expect(ComponentFence.sent(summary: "a\u{202E}b\u{7}", json: nil) == "The component sent a result: \"ab\"")
    }
}
