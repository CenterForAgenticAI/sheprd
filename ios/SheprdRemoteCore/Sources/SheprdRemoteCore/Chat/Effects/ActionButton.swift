import Foundation

/// An action button an agent puts in its reply, written as a line of its
/// own (`docs/rich-chat.md`, Action buttons, and
/// `sheprd-chat-protocol/src/action_button.rs`):
///
/// ```text
/// The Android build is ready.
/// ::button[Install with OTA](https://example.com/ota/abc)
/// ::button[Open the PR](https://github.com/o/r/pull/1)
/// ```
///
/// Consecutive button lines, blank lines between them allowed, draw as one
/// row; the first is the primary one. A tap opens the link as the same link
/// in prose would.
public struct ActionButton: Hashable, Sendable {
    /// The most characters, as Unicode scalars the way Rust counts them, a
    /// label may have; a line with a longer one shows as written.
    public static let maxLabel = 40
    /// The most UTF-8 bytes a destination may have.
    public static let maxURLBytes = 2_048
    /// The most buttons a reply draws; later button lines show as links.
    public static let maxButtons = 8

    /// The label, trimmed, without brackets or control characters.
    public var label: String
    /// The destination as written, trimmed, without whitespace or
    /// parentheses. Whether it opens is the chat's link rule (`link`).
    public var url: String

    public init(label: String, url: String) {
        self.label = label
        self.url = url
    }

    /// The button `line` draws: indented by three spaces at most and no
    /// tab, then `::button[label](url)` and nothing after it but spaces.
    public init?(line: String) {
        // Only spaces indent it, as `directive` has it; a tab makes it code.
        let unindented = line.drop { $0 == " " }
        guard line.count - unindented.count <= 3, unindented.first != "\t" else { return nil }
        let full = Self.trimmed(unindented, leading: false)
        guard full.hasPrefix("::button["), full.hasSuffix(")") else { return nil }
        let rest = full.dropFirst("::button[".count).dropLast()
        guard let split = rest.range(of: "](") else { return nil }
        let label = Self.trimmed(rest[..<split.lowerBound])
        let url = Self.trimmed(rest[split.upperBound...])
        let labelOK = (1...Self.maxLabel).contains(label.unicodeScalars.count)
            && !label.unicodeScalars.contains { $0.properties.generalCategory == .control || $0 == "[" || $0 == "]" }
        let urlOK = (1...Self.maxURLBytes).contains(url.utf8.count)
            && !url.unicodeScalars.contains {
                $0.properties.isWhitespace || $0.properties.generalCategory == .control || $0 == "(" || $0 == ")"
            }
        guard labelOK, urlOK else { return nil }
        self.label = String(label)
        self.url = String(url)
    }

    /// The button as an ordinary Markdown link, for where no button draws.
    public var markdown: String { "[\(label)](\(url))" }

    /// The link a tap opens: the one the same Markdown link in prose keeps
    /// (`InlineMarkdown`), so a button follows no link prose would not.
    /// `nil` when prose would show the label without a link.
    public var link: URL? {
        InlineMarkdown.attributed(markdown).runs.lazy.compactMap(\.link).first
    }

    /// `text` with Unicode whitespace trimmed from both ends, as Rust's
    /// `str::trim`, or only from its end, as `str::trim_end`.
    private static func trimmed(_ text: Substring, leading: Bool = true) -> Substring {
        let scalars = text.unicodeScalars
        guard let last = scalars.lastIndex(where: { !$0.properties.isWhitespace }) else { return "" }
        let first = leading ? scalars.firstIndex { !$0.properties.isWhitespace } ?? last : scalars.startIndex
        return Substring(scalars[first...last])
    }

    /// `line` with each `::button[label](url)` in it replaced by its label,
    /// as a one-line excerpt of a reply shows it.
    static func labels(in line: String) -> String {
        var out = ""
        var rest = Substring(line)
        while let start = rest.range(of: "::button[") {
            out += rest[..<start.lowerBound]
            // A label may hold `(` and `)` but no `]`, and a destination no
            // `)`: the label ends at the first `](`, the line at the next `)`.
            guard let middle = rest[start.upperBound...].range(of: "]("),
                  let close = rest[middle.upperBound...].firstIndex(of: ")"),
                  let button = ActionButton(line: String(rest[start.lowerBound...close]))
            else {
                out += rest[start]
                rest = rest[start.upperBound...]
                continue
            }
            out += button.label
            rest = rest[rest.index(after: close)...]
        }
        return out + rest
    }
}
