import Foundation

/// A Luau component an agent shows in its chat, as a ```` ```sheprd-luau ````
/// fence (`sheprd_chat_protocol::component`), and the message a result it
/// sends makes.
public enum ComponentFence {
    public static let language = "sheprd-luau"
    /// Bytes of a component's source; a longer one stays code.
    public static let maxSource = 32 * 1024
    /// Bytes of a result's data as JSON; larger data is left out.
    static let maxData = 8 * 1024
    private static let maxSummary = 300

    /// Whether a fence runs, rather than shows as code: only once it is
    /// `closed`, so an answer still being written never runs half of one.
    public static func runs(_ language: String?, _ source: String, closed: Bool) -> Bool {
        closed && language == Self.language && source.utf8.count <= maxSource
    }

    /// The message-box text for a result, as the desktop writes it: for the
    /// agent, so in English, its summary on one line and its data as JSON.
    public static func sent(summary: String, json: String?) -> String {
        let line = safe(summary).split(whereSeparator: \.isWhitespace).joined(separator: " ").prefix(maxSummary)
        var text = line.isEmpty ? "The component sent a result" : "The component sent a result: \"\(line)\""
        guard let json else { return text }
        let data = safe(json)
        guard data.utf8.count <= maxData else {
            return text + "\n(Its data, over 8 KB as JSON, was left out.)"
        }
        let longest = data.split { $0 != "`" }.map(\.count).max() ?? 0
        let fence = String(repeating: "`", count: max(longest, 2) + 1)
        text += "\n\(fence)json\n\(data)\n\(fence)"
        return text
    }

    /// Without control and invisible direction characters, which could hide
    /// what the person is about to send.
    private static func safe(_ text: String) -> String {
        String(String.UnicodeScalarView(text.unicodeScalars.filter { scalar in
            switch scalar.properties.generalCategory {
            case .control: scalar == "\n" || scalar == "\t"
            case .format: scalar == "\u{200D}"
            default: true
            }
        }))
    }
}
