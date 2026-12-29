import Foundation

/// How a chat's title relates to its prompts.
public enum ChatTitle {
    /// Whether `title` only repeats the start of `prompt`, as the desktop
    /// names a chat after its latest prompt: the prompt's words on one line,
    /// cut with an ellipsis. A view showing both can then show the prompt alone.
    public static func repeats(_ title: String, prompt: String) -> Bool {
        let shown = words(title.trimmingCharacters(in: .whitespacesAndNewlines))
        let cut = shown.hasSuffix("\u{2026}") ? String(shown.dropLast()) : shown
        let head = cut.trimmingCharacters(in: .whitespaces)
        return !head.isEmpty && words(prompt).hasPrefix(head)
    }

    /// A prompt as a title and its panel show it: on one line, a brief's
    /// goal alone, and whole.
    public struct Prompt: Equatable, Sendable {
        public let id: EntryId
        public let line: String
        public let full: String

        public init(id: EntryId, line: String, full: String) {
            self.id = id
            self.line = line
            self.full = full
        }
    }

    /// The title ribbon of a chat whose panel shows its prompts.
    public struct Ribbon: Equatable, Sendable {
        public let title: String
        /// Whether `title` is the first prompt, which the subtitle then says.
        public let namesFirst: Bool
        /// The first prompt, unless it is also the latest.
        public let first: Prompt?
        public let latest: Prompt
    }

    /// What the title ribbon says of a chat's prompts, or nil when it names
    /// neither. A title that only repeats the `latest` prompt gives way to
    /// the `first` one, which says what the chat is for; a chat with its own
    /// name keeps it, and its panel has both prompts.
    public static func ribbon(title: String, first: Prompt?, latest: Prompt?) -> Ribbon? {
        guard let latest else { return nil }
        let earlier = first.flatMap { $0.id == latest.id || words($0.line).isEmpty ? nil : $0 }
        let repeated = repeats(title, prompt: latest.line) || repeats(title, prompt: latest.full)
        guard repeated || earlier != nil else { return nil }
        let naming = repeated ? earlier : nil
        return Ribbon(title: naming.map { words($0.line) } ?? title, namesFirst: naming != nil, first: earlier, latest: latest)
    }

    private static func words(_ text: String) -> String {
        text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }
}
