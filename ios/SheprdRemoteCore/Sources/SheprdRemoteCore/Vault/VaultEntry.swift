import Foundation

/// Who may be offered a secret (`docs/mobile-secret-vault-plan.md`,
/// Scoping). Computers are named by device id, so a renamed computer keeps
/// its secrets; repositories by their normalized remote URL.
public struct VaultScope: Codable, Equatable, Hashable, Sendable {
    public var anyComputer: Bool
    public var computers: [String]
    public var repositories: [String]

    public init(anyComputer: Bool = false, computers: [String] = [], repositories: [String] = []) {
        self.anyComputer = anyComputer
        self.computers = computers
        self.repositories = repositories
    }

    enum CodingKeys: String, CodingKey {
        case anyComputer = "any_computer"
        case computers, repositories
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        anyComputer = try c.decodeIfPresent(Bool.self, forKey: .anyComputer) ?? false
        computers = try c.decodeIfPresent([String].self, forKey: .computers) ?? []
        repositories = try c.decodeIfPresent([String].self, forKey: .repositories) ?? []
    }

    /// Trimmed, without blanks or repeats, in the order given.
    public func normalized() -> VaultScope {
        func clean(_ items: [String]) -> [String] {
            var seen = Set<String>()
            return items
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty && seen.insert($0).inserted }
        }
        return VaultScope(anyComputer: anyComputer, computers: clean(computers), repositories: clean(repositories))
    }

    /// Where a deploy or a send writes when it names no destination.
    public var defaultDestination: String { anyComputer ? "env" : "env-file:.env.local" }
}

/// The parts of a record the person edits, apart from the value.
public struct VaultDraft: Equatable, Sendable {
    public var name: String
    public var label: String
    public var note: String
    public var scope: VaultScope

    public init(name: String = "", label: String = "", note: String = "", scope: VaultScope = VaultScope()) {
        self.name = name
        self.label = label
        self.note = note
        self.scope = scope
    }

    /// The draft as it is stored: name and label trimmed, scope cleaned.
    public func normalized() -> VaultDraft {
        VaultDraft(
            name: name.trimmingCharacters(in: .whitespacesAndNewlines),
            label: label.trimmingCharacters(in: .whitespacesAndNewlines),
            note: note,
            scope: scope.normalized()
        )
    }

    public func check() throws(VaultError) {
        try VaultRules.checkName(name)
        try VaultRules.checkLabel(label)
        try VaultRules.checkNote(note)
    }
}

/// One secret: its metadata and its sealed value. Encoded in snake_case,
/// the same on iOS and Android.
public struct VaultEntry: Codable, Equatable, Identifiable, Sendable {
    /// A lowercase UUID, stable across renames, and part of the value's
    /// associated data exactly as written here.
    public var id: String
    public var name: String
    public var label: String
    public var note: String
    public var scope: VaultScope
    public var defaultDestination: String
    /// Unix seconds.
    public var created: Int64
    public var updated: Int64
    /// `VaultSeal`: standard base64 of nonce, ciphertext, and tag.
    public var sealed: String

    public init(
        id: String, name: String, label: String = "", note: String = "", scope: VaultScope = VaultScope(),
        defaultDestination: String? = nil, created: Int64, updated: Int64, sealed: String
    ) {
        self.id = id
        self.name = name
        self.label = label
        self.note = note
        self.scope = scope
        self.defaultDestination = defaultDestination ?? scope.defaultDestination
        self.created = created
        self.updated = updated
        self.sealed = sealed
    }

    enum CodingKeys: String, CodingKey {
        case id, name, label, note, scope, created, updated, sealed
        case defaultDestination = "default_destination"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        label = try c.decodeIfPresent(String.self, forKey: .label) ?? ""
        note = try c.decodeIfPresent(String.self, forKey: .note) ?? ""
        scope = try c.decodeIfPresent(VaultScope.self, forKey: .scope) ?? VaultScope()
        defaultDestination = try c.decodeIfPresent(String.self, forKey: .defaultDestination) ?? scope.defaultDestination
        created = try c.decode(Int64.self, forKey: .created)
        updated = try c.decode(Int64.self, forKey: .updated)
        sealed = try c.decode(String.self, forKey: .sealed)
    }

    public var draft: VaultDraft { VaultDraft(name: name, label: label, note: note, scope: scope) }

    /// A fresh record id.
    public static func newID() -> String { UUID().uuidString.lowercased() }
}
