import Foundation

/// What one line of an agent's reply, outside code, is as a chat directive.
/// This is the grammar of `sheprd_chat_protocol::directive` on the computer,
/// and `Fixtures/chat_directives.json` holds the Rust, Swift, and Kotlin
/// readers to the same cases. Each reader skips code fences itself.
///
/// Agents do not always write a bubble as its own three lines, so two slips
/// still play: a second effect name picks the effect (`:::slam loud`), and
/// the text and its closing `:::` may share the opening's line
/// (`:::loud Rotate the key. :::`) or end the text's last line.
public enum ChatDirective: Hashable, Sendable {
    /// `::confetti`: a screen effect.
    case screen(ScreenEffect)
    /// `::cue yubikey`: a cue, by the name written, which a reader checks.
    case cue(String)
    /// `:::slam`: a bubble's opening, with any text after its name, and
    /// whether the line ends the bubble too.
    case bubble(BubbleEffect, text: String, closed: Bool)
    /// `:::modal Title`: an interaction block's opening.
    case interaction(InteractionDirective, title: String)
    /// `:::`: the end of a block.
    case close

    /// What `line` is when it is a directive: indented by three spaces at
    /// most and no tab. `nil` for prose, and for a name no reader knows.
    public init?(line: String) {
        guard let trimmed = directive(line) else { return nil }
        if trimmed.hasPrefix(":::") {
            let block = trimmed.dropFirst(3)
            if block.isEmpty {
                self = .close
                return
            }
            let (name, rest) = Self.word(block)
            if let kind = InteractionDirective(rawValue: name) {
                self = .interaction(kind, title: rest)
                return
            }
            guard var effect = BubbleEffect(rawValue: name) else { return nil }
            var text = rest
            let (second, after) = Self.word(Substring(text))
            if let chosen = BubbleEffect(rawValue: second) {
                effect = chosen
                text = after
            }
            if let before = Self.ends(text) {
                self = .bubble(effect, text: before, closed: true)
            } else {
                self = .bubble(effect, text: text, closed: false)
            }
            return
        }
        guard trimmed.hasPrefix("::") else { return nil }
        let name = trimmed.dropFirst(2)
        if let effect = ScreenEffect(rawValue: String(name)) {
            self = .screen(effect)
            return
        }
        guard name.hasPrefix("cue") else { return nil }
        let cue = name.dropFirst(3)
        guard let space = cue.first, space == " " || space == "\t" else { return nil }
        let written = cue.trimmingCharacters(in: .whitespaces)
        guard !written.isEmpty else { return nil }
        self = .cue(written)
    }

    /// Whether `line` is the bare `:::` that ends an interaction block.
    public static func closes(_ line: String) -> Bool {
        line.trimmingCharacters(in: .whitespaces) == ":::"
    }

    /// Where a bubble ends on `line`, a line inside it: `""` for a bare
    /// `:::`, the text before it for a line that ends with ` :::`, and `nil`
    /// for a line the bubble goes on past.
    public static func bubbleEnd(_ line: String) -> String? {
        if closes(line) { return "" }
        return ends(trimEnd(Substring(line)))
    }

    /// `text` before a closing `:::` that ends it after a space, trimmed.
    private static func ends(_ text: String) -> String? {
        if text == ":::" { return "" }
        guard text.hasSuffix(":::") else { return nil }
        let before = text.dropLast(3)
        guard let last = before.last, last == " " || last == "\t" else { return nil }
        return trimEnd(before)
    }

    /// `text`'s first word, and the rest of it trimmed.
    private static func word(_ text: Substring) -> (String, String) {
        let text = text.drop { $0 == " " || $0 == "\t" }
        guard let space = text.firstIndex(where: { $0 == " " || $0 == "\t" }) else { return (String(text), "") }
        return (String(text[..<space]), text[space...].trimmingCharacters(in: .whitespaces))
    }

    private static func trimEnd(_ text: Substring) -> String {
        var text = text
        while let last = text.last, last.isWhitespace { text.removeLast() }
        return String(text)
    }
}
