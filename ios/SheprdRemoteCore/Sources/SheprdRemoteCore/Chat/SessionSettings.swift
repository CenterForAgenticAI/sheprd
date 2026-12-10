/// Where each of a chat's settings goes in the Session sheet. The agent's
/// mode setting wins over its older list of modes, as on the desktop, so
/// the sheet never shows two modes.
public struct SessionSettings: Hashable, Sendable {
    /// One setting picked from a list of choices.
    public struct Picker: Hashable, Sendable {
        public var name: String
        public var choices: [Choice]
        public var current: String
        /// The setting it changes; `nil` for the older list of modes.
        public var option: String?

        /// The choice the chat is on, while the agent still offers it.
        public var picked: Choice? { choices.first { $0.id == current } }

        /// What picking `choice` sends.
        public func command(_ choice: String) -> ChatCommand {
            option.map { .setOption(id: $0, value: .choice(choice)) } ?? .setMode(choice)
        }
    }

    public var mode: Picker?
    /// The thinking level, when there is more than one to pick from.
    public var thinking: Picker?
    /// Every other setting, in the agent's order.
    public var others: [ConfigOption]

    public init(_ transcript: Transcript) {
        var others = transcript.options
        /// Takes the first setting of `category` with at least `count` choices.
        func take(_ category: OptionCategory, atLeast count: Int) -> Picker? {
            for (index, option) in others.enumerated() where option.category == category {
                guard case let .select(choices, current) = option.kind, choices.count >= count else { continue }
                others.remove(at: index)
                return Picker(name: option.name, choices: choices, current: current, option: option.id)
            }
            return nil
        }
        mode = take(.mode, atLeast: 1)
        thinking = take(.thoughtLevel, atLeast: 2)
        if mode == nil, let modes = transcript.modes, !modes.available.isEmpty {
            mode = Picker(
                name: "Mode",
                choices: modes.available.map { Choice(description: $0.description, id: $0.id, name: $0.name) },
                current: modes.current
            )
        }
        self.others = others
    }
}
