import Foundation

/// Direct movies share the same filename rules in Files, chat and the Library.
public enum VideoSource {
    public static func isFile(_ path: String) -> Bool {
        guard let dot = path.lastIndex(of: ".") else { return false }
        return ["mp4", "mov", "m4v", "webm"].contains(path[path.index(after: dot)...].lowercased())
    }

    public static func isStream(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", url.host()?.isEmpty == false,
              url.user() == nil, url.password() == nil else { return false }
        return isFile(url.lastPathComponent) || url.pathExtension.lowercased() == "m3u8"
    }
}

/// A video an agent linked alone in a paragraph. The path only identifies a
/// Library item: it is never opened as a URL or used to request a file from
/// the host.
public struct ChatVideo: Hashable, Sendable {
    public enum Source: Hashable, Sendable {
        /// A file on the chat's computer, looked up in its Library.
        case sent(path: String)
        /// A copy published with `sheprd phone share`.
        case shared(SharedFileLink)
    }

    public let source: Source
    /// The file's name.
    public let name: String
    /// What the agent called it, else the file's name.
    public let title: String
    /// The link's quoted title.
    public let detail: String?

    public init?(_ block: MarkdownBlock) {
        guard case let .paragraph(paragraph) = block, paragraph.utf8.count <= 8192, !paragraph.contains("\n") else { return nil }
        // Agents also write a video as they would a picture.
        let text = paragraph.hasPrefix("![") ? paragraph.dropFirst() : paragraph[...]
        guard text.first == "[", text.last == ")", let split = text.firstIndex(of: "]"),
              text[split...].hasPrefix("](") else { return nil }
        let inside = text[split...].dropFirst(2).dropLast()
        let target: Substring
        let rest: Substring
        if inside.first == "<" {
            guard let end = inside.firstIndex(of: ">") else { return nil }
            target = inside[inside.index(after: inside.startIndex)..<end]
            rest = inside[inside.index(after: end)...]
        } else {
            let end = inside.firstIndex(where: \.isWhitespace) ?? inside.endIndex
            target = inside[..<end]
            rest = inside[end...]
            guard !target.contains("](") else { return nil }
        }
        guard !target.contains("<"), !target.contains(">"), let detail = Self.quoted(rest) else { return nil }
        if let url = URL(string: String(target)), let shared = SharedFileLink(url) {
            source = .shared(shared)
            name = shared.filename
        } else {
            guard target.first == "/", !target.hasPrefix("//"),
                  let filename = target.split(separator: "/", omittingEmptySubsequences: false).last else { return nil }
            source = .sent(path: String(target))
            name = String(filename)
        }
        guard VideoSource.isFile(name) else { return nil }
        let label = Self.plain(text[text.index(after: text.startIndex)..<split])
        title = label.isEmpty ? name : label
        self.detail = detail.isEmpty ? nil : detail
    }

    /// The lookup of a file the chat sent; `nil` for a published copy, which
    /// its link names.
    public func request(pane: String, epoch: UUID, entry: EntryId) -> ChatVideoRequest? {
        guard case let .sent(path) = source else { return nil }
        return ChatVideoRequest(pane: pane, epoch: epoch, entry: entry, path: path)
    }

    /// A link's title after its target: empty without one, `nil` when what
    /// is there is not a title.
    private static func quoted(_ rest: Substring) -> String? {
        let text = rest.trimmingCharacters(in: .whitespaces)
        if text.isEmpty { return "" }
        guard rest.first?.isWhitespace == true, text.count >= 2, let quote = text.first,
              quote == "\"" || quote == "'", text.last == quote else { return nil }
        return plain(text.dropFirst().dropLast())
    }

    /// `text` without Markdown's backslash escapes of punctuation.
    private static func plain(_ text: Substring) -> String {
        var out = ""
        var escaped = false
        for character in text {
            if !escaped, character == "\\" { escaped = true; continue }
            if escaped, !(character.isASCII && (character.isPunctuation || character.isSymbol)) { out.append("\\") }
            out.append(character)
            escaped = false
        }
        if escaped { out.append("\\") }
        return out.trimmingCharacters(in: .whitespaces)
    }
}

public struct ChatVideoRequest: Encodable, Sendable {
    let pane: String
    let epoch: UUID
    let entry: EntryId
    let path: String
}
