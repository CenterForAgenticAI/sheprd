import Foundation
import Synchronization

/// A chat's closed Mermaid or Graphviz DOT fence as an SVG, drawn by the
/// desktop's own diagram crate through `sheprd-fleet-ffi`
/// (`crates/sheprd-fleet-ffi/src/diagram.rs`). A fence it does not draw
/// (another kind, one that does not parse, or one past the desktop's caps)
/// answers nil and stays code.
public struct FenceDiagram: Equatable, Sendable {
    /// The picture, on a clear background, in the light or dark palette.
    public let svg: String
    public let width: Double
    public let height: Double

    /// The fence languages drawn, as the desktop's `diagram::is_diagram`.
    public static let languages: Set<String> = ["mermaid", "dot", "graphviz", "gv"]

    public static func isDiagram(_ language: String?) -> Bool {
        language.map { languages.contains($0.lowercased()) } ?? false
    }

    /// Whether a fence shows as a diagram rather than code: it must be
    /// closed, as one still streaming stays code until its closing line
    /// arrives, so its card never jumps while the agent writes.
    public static func draws(language: String?, source: String, closed: Bool) -> Bool {
        closed && render(language: language, source: source, dark: false) != nil
    }

    /// `source` drawn as a diagram, or nil to show it as code. Answers are
    /// kept, misses too, so a chat that lays its rows out again does not
    /// parse a fence again.
    public static func render(language: String?, source: String, dark: Bool) -> FenceDiagram? {
        guard let language, isDiagram(language) else { return nil }
        let key = Key(language: language.lowercased(), source: source, dark: dark)
        if let kept = cache.withLock({ $0[key] }) { return kept }
        let drawn = draw(key)
        cache.withLock { kept in
            if kept.count >= maxKept { kept.removeAll(keepingCapacity: true) }
            kept[key] = drawn
        }
        return drawn
    }

    /// Diagrams kept, light and dark counted apart: a long chat's worth.
    static let maxKept = 64

    private struct Key: Hashable {
        let language: String
        let source: String
        let dark: Bool
    }

    private struct Request: Encodable {
        var call = "diagram"
        let language: String
        let source: String
        let dark: Bool
    }

    private struct Answer: Decodable {
        let svg: String
        let width: Double
        let height: Double
    }

    private static let cache = Mutex<[Key: FenceDiagram?]>([:])

    private static func draw(_ key: Key) -> FenceDiagram? {
        let request = Request(language: key.language, source: key.source, dark: key.dark)
        guard let data = try? FleetLogFFI.call(request),
              let answer = try? JSONDecoder().decode(Answer.self, from: data),
              answer.width > 0, answer.height > 0
        else { return nil }
        return FenceDiagram(svg: answer.svg, width: answer.width, height: answer.height)
    }
}
