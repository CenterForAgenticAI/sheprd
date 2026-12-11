import Foundation

/// A `::next` line of an agent's reply: a message the agent suggests the
/// person send next, which the chat offers as a button above the composer
/// (`sheprd-chat-protocol` `next_step` on the computer). The line itself
/// never shows, nor is it read aloud.
public struct NextDirective: Hashable, Sendable {
    /// The most characters, as Unicode scalars the way Rust counts them, a
    /// suggestion may have; a longer one is dropped, never cut.
    public static let maxLength = 200
    /// The most suggestions a reply offers: its first ones, best first.
    public static let maxOffered = 3

    /// Adds `text`, a `::next` line's, to the suggestions `offered` so far:
    /// in the order written, without exact duplicates, the first
    /// `maxOffered` only.
    public static func offer(_ text: String?, to offered: inout [String]) {
        guard let text, offered.count < maxOffered, !offered.contains(text) else { return }
        offered.append(text)
    }

    /// What it suggests: `nil` for a `::next` with no text, or one too long.
    public var text: String?

    /// The directive `line` is: `::next`, then at least one space or tab
    /// and the suggestion, indented by three spaces at most.
    public init?(line: String) {
        guard let trimmed = directive(line), trimmed.hasPrefix("::next") else { return nil }
        let rest = trimmed.dropFirst("::next".count)
        guard rest.isEmpty || rest.first == " " || rest.first == "\t" else { return nil }
        let words = rest.trimmingCharacters(in: .whitespaces)
        text = words.isEmpty || words.unicodeScalars.count > Self.maxLength ? nil : words
    }
}

extension AgentMessage {
    /// The suggestions `text`'s `::next` lines offer, without parsing its
    /// Markdown: those with text, outside code, in order, without
    /// duplicates, at most `NextDirective.maxOffered`, the best first.
    /// Agrees with `parse(_:).nextSteps`.
    public static func nextSteps(in text: String) -> [String] {
        guard text.contains("::next") else { return [] }
        var fence: OpenFence?
        var next: [String] = []
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = raw.hasSuffix("\r") ? String(raw.dropLast()) : String(raw)
            if let open = fence {
                if open.closes(line) { fence = nil }
            } else if let open = OpenFence(opening: line) {
                fence = open
            } else if let directive = NextDirective(line: line) {
                NextDirective.offer(directive.text, to: &next)
            }
        }
        return next
    }
}

/// When a chat offers its agent's suggested next messages (`::next`) as
/// buttons above the composer.
public enum NextStep {
    /// The suggestions the chat offers, best first and never empty, and
    /// the agent message they came with, which dismissing them is
    /// remembered by.
    public struct Offer: Hashable, Sendable {
        public var entry: EntryId
        public var texts: [String]

        public init(entry: EntryId, texts: [String]) {
            self.entry = entry
            self.texts = texts
        }

        /// The main suggestion.
        public var text: String { texts.first ?? "" }
    }

    /// The suggestions `transcript` offers: the last agent message's, when
    /// nothing was said after it, the turn is over with nothing waiting on
    /// the person, and it is not the one `dismissed`. The composer offers
    /// it only while empty.
    public static func offer(in transcript: Transcript, dismissed: EntryId? = nil) -> Offer? {
        guard transcript.status == .idle, transcript.turn == nil, !transcript.readOnly,
              transcript.permissions.isEmpty, transcript.queued.isEmpty
        else { return nil }
        for entry in transcript.entries.reversed() {
            switch entry.kind {
            case .user, .image(author: .user, _, _):
                return nil
            case let .agent(text):
                let next = AgentMessage.nextSteps(in: text)
                guard entry.id != dismissed, !next.isEmpty else { return nil }
                return Offer(entry: entry.id, texts: next)
            case .thought, .image, .tool, .turn, .notice:
                continue
            }
        }
        return nil
    }
}
