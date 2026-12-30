import Foundation

/// What the person has an agent act as, such as a reviewer
/// (`sheprd_chat_protocol::Role`).
public struct AgentRole: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    /// A mark by name, such as `shield`; one this app does not know draws as
    /// a star.
    public var icon: String
    /// A key of `Tokens.role`; one this app does not know draws as slate.
    public var color: String

    public init(id: String, name: String, icon: String = "other", color: String = "other") {
        self.id = id
        self.name = name
        self.icon = icon
        self.color = color
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        icon = try c.decodeIfPresent(String.self, forKey: .icon) ?? "other"
        color = try c.decodeIfPresent(String.self, forKey: .color) ?? "other"
    }
}

/// Part of a conversation held under one role, or none, after entry `after`;
/// `nil` from the start.
public struct RoleStretch: Codable, Hashable, Sendable {
    public var after: EntryId?
    public var role: AgentRole?

    public init(after: EntryId? = nil, role: AgentRole? = nil) {
        self.after = after
        self.role = role
    }
}

/// Which role held the conversation when, oldest first.
public struct Roles: Codable, Hashable, Sendable {
    public var stretches: [RoleStretch]

    public init(stretches: [RoleStretch] = []) { self.stretches = stretches }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        stretches = try c.decodeIfPresent([RoleStretch].self, forKey: .stretches) ?? []
    }

    /// The role the agent acts in now.
    public var current: AgentRole? { stretches.last?.role }

    /// The role the prompt `entry` was sent in.
    public func at(_ entry: EntryId) -> AgentRole? {
        stretches.last { stretch in stretch.after.map { $0 < entry } ?? true }?.role
    }
}

/// What a prompt shows of roles: the one its answer was given in, and the
/// switch it came with.
public struct PromptRole: Hashable, Sendable {
    public var role: AgentRole?
    public var was: AgentRole?
    public var switched: Bool

    public init(role: AgentRole?, was: AgentRole?, switched: Bool) {
        self.role = role
        self.was = was
        self.switched = switched
    }

    /// The words of the switch, as the desktop says them.
    public var switchText: String {
        switch (role, was) {
        case let (role?, was?): "Now \(role.name) · was \(was.name)"
        case let (role?, nil): "Now \(role.name)"
        case let (nil, was): "No role · was \(was?.name ?? "")"
        }
    }

    /// The roles of `prompts`, in order. The role a conversation starts in is
    /// no switch, and one picked while a turn runs takes over with the next
    /// prompt.
    public static func of(_ roles: Roles?, prompts: [EntryId]) -> [EntryId: PromptRole] {
        guard let roles, !roles.stretches.isEmpty else { return [:] }
        var found: [EntryId: PromptRole] = [:]
        var last: AgentRole?
        for (index, prompt) in prompts.enumerated() {
            let role = roles.at(prompt)
            found[prompt] = PromptRole(role: role, was: last, switched: index > 0 && role != last)
            last = role
        }
        return found
    }
}

/// A role with what it tells the agent: listed by `GET /api/v2/roles`, and
/// sent back to pick it.
public struct RoleBrief: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var icon: String
    public var color: String
    public var instructions: String
    public var model: String?
    public var modes: [String]

    public init(id: String, name: String, icon: String = "other", color: String = "other", instructions: String, model: String? = nil, modes: [String] = []) {
        self.id = id
        self.name = name
        self.icon = icon
        self.color = color
        self.instructions = instructions
        self.model = model
        self.modes = modes
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        icon = try c.decodeIfPresent(String.self, forKey: .icon) ?? "other"
        color = try c.decodeIfPresent(String.self, forKey: .color) ?? "other"
        instructions = try c.decode(String.self, forKey: .instructions)
        model = try c.decodeIfPresent(String.self, forKey: .model)
        modes = try c.decodeIfPresent([String].self, forKey: .modes) ?? []
    }

    public var role: AgentRole { AgentRole(id: id, name: name, icon: icon, color: color) }

    /// The permission mode it asks for first, as a short word beside its name.
    public var modeLabel: String? { modes.first?.replacingOccurrences(of: "_", with: "-") }

    /// The first line of its instructions, on what the agent does:
    /// "You are the builder: you turn…" reads "You turn…".
    public var summary: String {
        let lines = instructions.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
        var line = lines.first { !$0.isEmpty } ?? ""
        if line.hasPrefix("You are"), let colon = line.range(of: ": ") {
            line = String(line[colon.upperBound...])
        }
        return line.prefix(1).uppercased() + line.dropFirst()
    }
}

/// The roles a computer offers (`GET /api/v2/roles`).
public struct RoleList: Codable, Hashable, Sendable {
    public var roles: [RoleBrief]

    public init(roles: [RoleBrief] = []) { self.roles = roles }
}
