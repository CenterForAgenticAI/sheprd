/// What a chat was started with (`GET /api/v2/chat/{pane}/first-prompt`).
public struct FirstPrompt: Codable, Hashable, Sendable {
    public let id: EntryId
    public let text: String

    public init(id: EntryId, text: String) {
        self.id = id
        self.text = text
    }

    /// The first prompt of a transcript that still reaches back to it.
    public init?(of live: Transcript) {
        guard !live.truncated else { return nil }
        for entry in live.entries {
            guard case let .user(text, _) = entry.kind else { continue }
            self.init(id: entry.id, text: text)
            return
        }
        return nil
    }
}
