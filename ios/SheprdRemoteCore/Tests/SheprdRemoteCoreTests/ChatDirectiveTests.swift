import Foundation
import Testing
@testable import SheprdRemoteCore

/// Runs `Fixtures/chat_directives.json`, the cases the computer's
/// `sheprd_chat_protocol::directive` and Android's `ChatDirective` run too.
@Suite struct ChatDirectiveTests {
    struct Written: Decodable, Equatable {
        var kind: String
        var name: String?
        var text: String?
        var closed: Bool?
        var title: String?
    }

    struct Case: Decodable {
        var line: String
        var directive: Written?
    }

    struct End: Decodable {
        var line: String
        var end: String?
    }

    struct Fixture: Decodable {
        var lines: [Case]
        var bubble_ends: [End]
    }

    private func fixture() throws -> Fixture {
        let url = try #require(Bundle.module.url(forResource: "Fixtures/chat_directives", withExtension: "json"))
        return try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
    }

    private func written(_ directive: ChatDirective?) -> Written? {
        switch directive {
        case nil: nil
        case .close: Written(kind: "close")
        case let .screen(effect): Written(kind: "screen", name: effect.rawValue)
        case let .cue(name): Written(kind: "cue", name: name)
        case let .interaction(kind, title): Written(kind: "interaction", name: kind.rawValue, title: title)
        case let .bubble(effect, text, closed): Written(kind: "bubble", name: effect.rawValue, text: text, closed: closed)
        }
    }

    @Test func everyLineReadsAsTheSharedCasesSay() throws {
        let cases = try fixture().lines
        #expect(cases.count > 20)
        for item in cases {
            #expect(written(ChatDirective(line: item.line)) == item.directive, "\(item.line)")
        }
    }

    @Test func everyBubbleEndsWhereTheSharedCasesSay() throws {
        for item in try fixture().bubble_ends {
            #expect(ChatDirective.bubbleEnd(item.line) == item.end, "\(item.line)")
        }
    }

    @Test func aBubbleWrittenOnOneLineStillPlays() {
        let message = AgentMessage.parse("Before\n:::slam loud Rotate the `centralus` key. :::\nAfter")
        #expect(message.bubbleEffects == [.loud])
        #expect(message.parts.count == 3)
        #expect(message.parts[1] == .bubble(.loud, [.paragraph("Rotate the `centralus` key.")]))
        let ended = AgentMessage.parse(":::gentle\nOne line,\nand the last. :::\nAfter")
        #expect(ended.bubbleEffects == [.gentle])
        #expect(ended.parts.last == .markdown([.paragraph("After")]))
    }

    @Test func aCodeFenceOpenedBesideTheEffectNameClosesInsideTheBubble() {
        for text in [":::slam ```text\nalpha\n```\n:::\nAfter", ":::slam ```text\n:::\n```\n:::\nAfter"] {
            let message = AgentMessage.parse(text)
            #expect(message.bubbleEffects == [.slam], "\(text)")
            #expect(message.parts.count == 2, "\(text)")
            #expect(message.parts.last == .markdown([.paragraph("After")]), "\(text)")
        }
    }
}
