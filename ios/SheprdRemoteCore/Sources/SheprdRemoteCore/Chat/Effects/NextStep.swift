import Foundation

/// A `::next` line of an agent's reply: the message the agent suggests the
/// person send next, which the chat offers as a button above the composer
/// (`push/directives.rs` `next_step` on the computer). The line itself
/// never shows, nor is it read aloud.
public struct NextDirective: Hashable, Sendable {
    /// The most characters, as Unicode scalars the way Rust counts them, a
    /// suggestion may have; a longer one is dropped, never cut.
    public static let maxLength = 200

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
    /// The suggestion `text`'s `::next` lines leave, without parsing its
    /// Markdown: the last one with text, outside code. Agrees with
    /// `parse(_:).next`.
    public static func nextStep(in text: String) -> String? {
        guard text.contains("::next") else { return nil }
        var fence: OpenFence?
        var next: String?
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = raw.hasSuffix("\r") ? String(raw.dropLast()) : String(raw)
            if let open = fence {
                if open.closes(line) { fence = nil }
            } else if let open = OpenFence(opening: line) {
                fence = open
            } else if let suggestion = NextDirective(line: line)?.text {
                next = suggestion
            }
        }
        return next
    }
}

/// When a chat offers its agent's suggested next message (`::next`) as a
/// button above the composer.
public enum NextStep {
    /// A suggestion the chat offers, and the agent message it came with,
    /// which dismissing it is remembered by.
    public struct Offer: Hashable, Sendable {
        public var entry: EntryId
        public var text: String

        public init(entry: EntryId, text: String) {
            self.entry = entry
            self.text = text
        }
    }

    /// The suggestion `transcript` offers: the last agent message's, when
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
                guard entry.id != dismissed, let next = AgentMessage.nextStep(in: text) else { return nil }
                return Offer(entry: entry.id, text: next)
            case .thought, .image, .tool, .turn, .notice:
                continue
            }
        }
        return nil
    }
}
