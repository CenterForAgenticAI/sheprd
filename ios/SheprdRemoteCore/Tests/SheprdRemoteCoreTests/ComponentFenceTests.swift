import Testing
@testable import SheprdRemoteCore

@Suite struct ComponentFenceTests {
    @Test func runsOnlyItsOwnFenceUpToItsLimit() {
        #expect(ComponentFence.runs("sheprd-luau", "return 1"))
        #expect(!ComponentFence.runs("luau", "return 1"))
        #expect(!ComponentFence.runs(nil, "return 1"))
        #expect(ComponentFence.runs("sheprd-luau", String(repeating: "x", count: ComponentFence.maxSource)))
        #expect(!ComponentFence.runs("sheprd-luau", String(repeating: "x", count: ComponentFence.maxSource + 1)))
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
