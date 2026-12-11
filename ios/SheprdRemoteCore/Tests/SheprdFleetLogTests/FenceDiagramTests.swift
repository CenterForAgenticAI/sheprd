@testable import SheprdFleetLog
import Testing

@Suite struct FenceDiagramTests {
    @Test func drawsAClosedMermaidFenceAsAnSVG() throws {
        let source = "graph LR\n  phone[Phone] --> relay --> desktop"
        #expect(FenceDiagram.draws(language: "mermaid", source: source, closed: true))
        let diagram = try #require(FenceDiagram.render(language: "Mermaid", source: source, dark: true))
        #expect(diagram.svg.hasPrefix("<svg"))
        #expect(diagram.svg.contains(">Phone</text>"))
        #expect(diagram.width > 0 && diagram.height > 0)
    }

    @Test func aStreamingFenceStaysCode() {
        #expect(!FenceDiagram.draws(language: "mermaid", source: "graph LR\n  a --> b", closed: false))
    }

    @Test func otherFencesStayCode() {
        #expect(!FenceDiagram.draws(language: "swift", source: "let a = 1", closed: true))
        #expect(!FenceDiagram.draws(language: nil, source: "graph LR\n  a --> b", closed: true))
        #expect(!FenceDiagram.draws(language: "mermaid", source: "pie title Pets\n  \"Dogs\" : 3", closed: true))
        #expect(!FenceDiagram.draws(language: "mermaid", source: "not a diagram", closed: true))
    }

    @Test func recognizesTheDesktopsDiagramLanguages() {
        for language in ["mermaid", "DOT", "graphviz", "gv"] {
            #expect(FenceDiagram.isDiagram(language))
        }
        #expect(!FenceDiagram.isDiagram("html"))
    }
}
