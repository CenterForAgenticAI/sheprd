import Foundation

/// One styled run of an agent row's one-line title or preview.
public struct RowSpan: Equatable, Sendable {
    public var text: String
    public var bold = false
    public var italic = false
    public var code = false
    public var link = false

    public init(_ text: String, bold: Bool = false, italic: Bool = false, code: Bool = false, link: Bool = false) {
        self.text = text
        self.bold = bold
        self.italic = italic
        self.code = code
        self.link = link
    }
}

/// Inline Markdown for list rows, mirroring Android `RowMarkdown`:
/// `**bold**`, `*italic*`, `` `code` ``, `[label](url)`, and bare
/// `http(s)://` URLs lose their marks and keep their look; a heading
/// flattened onto the line loses its `#`s. Rows open their chat on tap, so
/// links are only coloured, never followed. Unmatched marks stay as typed,
/// and a link the sender cut short (`[PR #1](https://gith`) still shows just
/// its label.
public enum RowMarkdown {
    public static func spans(_ text: String) -> [RowSpan] {
        var out: [RowSpan] = []
        parse(Array(text), bold: false, italic: false, into: &out)
        return out
    }

    /// The row's words without their marks, as VoiceOver should say them.
    public static func plain(_ text: String) -> String {
        spans(text).map(\.text).joined()
    }

    private static let urlTail: Set<Character> = [".", ",", ";", ":", "!", "?", ")", "\"", "'"]

    private static func parse(_ text: [Character], bold: Bool, italic: Bool, into out: inout [RowSpan]) {
        var plain = ""
        func flush() {
            if !plain.isEmpty { out.append(RowSpan(plain, bold: bold, italic: italic)) }
            plain = ""
        }
        func span(_ value: String, code: Bool = false, link: Bool = false) {
            flush()
            out.append(RowSpan(value, bold: bold, italic: italic, code: code, link: link))
        }

        var i = 0
        while i < text.count {
            let c = text[i]
            var next: Int?
            if c == "#", i == 0 || text[i - 1].isWhitespace {
                // A heading flattened onto the line keeps its words, not its `###`.
                var end = i
                while end < text.count, text[end] == "#" { end += 1 }
                if end - i <= 6, end < text.count, text[end] == " " { next = end + 1 }
            } else if c == "`" {
                if let end = index(of: ["`"], in: text, from: i + 1), end > i + 1 {
                    span(String(text[(i + 1)..<end]), code: true)
                    next = end + 1
                }
            } else if starts(text, i, "**") || starts(text, i, "__") {
                if let end = index(of: [c, c], in: text, from: i + 2), end > i + 2, wraps(text, i + 2, end),
                   c == "*" || atWordEdges(text, i, end + 1) {
                    flush()
                    parse(Array(text[(i + 2)..<end]), bold: true, italic: italic, into: &out)
                    next = end + 2
                }
            } else if c == "*" || c == "_" {
                if let end = index(of: [c], in: text, from: i + 1), end > i + 1, wraps(text, i + 1, end),
                   c == "*" || atWordEdges(text, i, end) {
                    flush()
                    parse(Array(text[(i + 1)..<end]), bold: bold, italic: true, into: &out)
                    next = end + 1
                }
            } else if c == "[" || (c == "!" && starts(text, i, "![")) {
                if let (label, end) = link(text, open: c == "!" ? i + 1 : i) {
                    // A picture shows its caption, as the chat does; a link its label.
                    if c == "!" {
                        flush()
                        plain += label
                    } else {
                        span(label, link: true)
                    }
                    next = end
                }
            } else if (starts(text, i, "https://") || starts(text, i, "http://")),
                      i == 0 || !(text[i - 1].isLetter || text[i - 1].isNumber) {
                var end = i
                while end < text.count, !text[end].isWhitespace { end += 1 }
                while end > i, urlTail.contains(text[end - 1]) { end -= 1 }
                span(String(text[i..<end]), link: true)
                next = end
            }
            if let next {
                i = next
            } else {
                plain.append(c)
                i += 1
            }
        }
        flush()
    }

    private static func starts(_ text: [Character], _ at: Int, _ prefix: String) -> Bool {
        let p = Array(prefix)
        return at + p.count <= text.count && Array(text[at..<(at + p.count)]) == p
    }

    private static func index(of needle: [Character], in text: [Character], from start: Int) -> Int? {
        guard start <= text.count - needle.count else { return nil }
        for i in start...(text.count - needle.count) where Array(text[i..<(i + needle.count)]) == needle {
            return i
        }
        return nil
    }

    /// Emphasis hugs its words: `* not *` stays as typed.
    private static func wraps(_ text: [Character], _ start: Int, _ end: Int) -> Bool {
        !text[start].isWhitespace && !text[end - 1].isWhitespace
    }

    /// `_` marks open after and close before a non-word character, so snake_case stays whole.
    private static func atWordEdges(_ text: [Character], _ open: Int, _ closeLast: Int) -> Bool {
        func isWord(_ c: Character) -> Bool { c.isLetter || c.isNumber || c == "_" }
        return (open == 0 || !isWord(text[open - 1])) && (closeLast + 1 >= text.count || !isWord(text[closeLast + 1]))
    }

    /// `[label](target)` at `open`: the label and the index after the link.
    private static func link(_ text: [Character], open: Int) -> (String, Int)? {
        guard let mid = index(of: ["]", "("], in: text, from: open + 1), mid > open + 1 else { return nil }
        let label = text[(open + 1)..<mid]
        if label.contains("[") { return nil }
        if let close = index(of: [")"], in: text, from: mid + 2) {
            guard close > mid + 2, !text[(mid + 2)..<close].contains(where: \.isWhitespace) else { return nil }
            return (String(label), close + 1)
        }
        // Cut short before its `)`: the rest of the line is the target.
        let rest = text[(mid + 2)...]
        guard !rest.isEmpty, !rest.contains(where: \.isWhitespace) else { return nil }
        return (String(label), text.count)
    }
}
