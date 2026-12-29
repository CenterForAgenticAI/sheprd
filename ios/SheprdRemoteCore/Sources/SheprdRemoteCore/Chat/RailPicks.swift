/// What the person ticked, switched, folded, and chose in one panel. It
/// stays on this phone: the agent never learns of it. As on the desktop, a
/// pick holds until it matches what the agent says.
public struct RailPicks: Hashable, Sendable {
    private var flags: [String: Bool] = [:]
    private var choices: [String: String] = [:]

    public init() {}

    public func isOn(_ id: String, default value: Bool) -> Bool { flags[id] ?? value }

    public mutating func set(_ id: String, on: Bool, default value: Bool) { flags[id] = on == value ? nil : on }

    public func choice(_ id: String, default value: String?) -> String? { choices[id] ?? value }

    public mutating func choose(_ id: String, _ option: String, default value: String?) {
        choices[id] = option == value ? nil : option
    }
}

/// The picks in every panel of the chats, by `Chat` and `ChatRail.Listed.id`,
/// for as long as the app runs: a page or a chat closed and opened again
/// shows them as they were.
public struct RailPickStore<Chat: Hashable & Sendable>: Sendable {
    private var chats: [Chat: [String: RailPicks]] = [:]

    public init() {}

    public subscript(chat: Chat, panel: String) -> RailPicks {
        get { chats[chat]?[panel] ?? RailPicks() }
        set { chats[chat, default: [:]][panel] = newValue }
    }

    /// Forgets the panels that `rail`, all the chat has now, no longer lists.
    public mutating func keep(_ chat: Chat, listed rail: ChatRail) {
        guard let picks = chats[chat] else { return }
        let ids = Set(rail.listed.map(\.id))
        let kept = picks.filter { ids.contains($0.key) }
        if kept.count != picks.count { chats[chat] = kept.isEmpty ? nil : kept }
    }

    public mutating func forget(where gone: (Chat) -> Bool) { chats = chats.filter { !gone($0.key) } }
}
