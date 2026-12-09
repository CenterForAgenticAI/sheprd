import CryptoKit
import Foundation

/// Adding, changing, and removing records, with every limit checked before
/// anything changes, so a refused edit leaves the vault as it was.
extension VaultFile {
    public func entry(_ id: String) -> VaultEntry? { entries.first { $0.id == id } }

    /// Whether `name` is free for the record `id` (nil for a new one).
    public func isNameFree(_ name: String, for id: String? = nil) -> Bool {
        !entries.contains { $0.name == name && $0.id != id }
    }

    /// Every check `add` (`id` nil) or `update` makes before sealing, so
    /// a refused edit shows why before any biometric prompt.
    public func check(_ id: String?, draft: VaultDraft, value: VaultSecret?) throws {
        let draft = draft.normalized()
        try draft.check()
        if let value { try VaultRules.checkValue(value) }
        if let id {
            guard entry(id) != nil else { throw VaultError.notFound }
        } else {
            guard value != nil else { throw VaultError.valueBlank }
            guard entries.count < VaultRules.maxEntries else { throw VaultError.full }
        }
        guard isNameFree(draft.name, for: id) else { throw VaultError.nameTaken }
    }

    /// Adds a record for `value`, sealed under `key`.
    @discardableResult
    public mutating func add(
        _ draft: VaultDraft, value: VaultSecret, key: SymmetricKey,
        now: Int64 = Int64(Date().timeIntervalSince1970), id: String = VaultEntry.newID()
    ) throws -> VaultEntry {
        try check(nil, draft: draft, value: value)
        let draft = draft.normalized()
        let entry = VaultEntry(
            id: id, name: draft.name, label: draft.label, note: draft.note, scope: draft.scope,
            created: now, updated: now,
            sealed: try VaultSeal.seal(value, id: id, name: draft.name, key: key)
        )
        entries.append(entry)
        return entry
    }

    /// Changes the record `id`. A new `value` is sealed in place of the
    /// old; a rename without one opens the old value and seals it again
    /// under the new name. Both need `key`; an edit of the label, note, or
    /// scope alone does not, and passes nil.
    @discardableResult
    public mutating func update(
        _ id: String, to draft: VaultDraft, value: VaultSecret? = nil, key: SymmetricKey?,
        now: Int64 = Int64(Date().timeIntervalSince1970)
    ) throws -> VaultEntry {
        try check(id, draft: draft, value: value)
        guard let index = entries.firstIndex(where: { $0.id == id }) else { throw VaultError.notFound }
        let draft = draft.normalized()
        var entry = entries[index]
        if value != nil || draft.name != entry.name {
            guard let key else { throw VaultError.open }
            let plain = try value ?? VaultSeal.open(entry.sealed, id: entry.id, name: entry.name, key: key)
            entry.sealed = try VaultSeal.seal(plain, id: entry.id, name: draft.name, key: key)
        }
        // A destination left at the old scope's default follows the scope.
        if entry.defaultDestination == entry.scope.defaultDestination {
            entry.defaultDestination = draft.scope.defaultDestination
        }
        entry.name = draft.name
        entry.label = draft.label
        entry.note = draft.note
        entry.scope = draft.scope
        entry.updated = now
        entries[index] = entry
        return entry
    }

    /// Whether saving `draft` (with or without a new value) needs the vault
    /// key, and so the biometric.
    public func needsKey(_ id: String?, draft: VaultDraft, newValue: Bool) -> Bool {
        guard let id, let entry = entry(id) else { return true }
        return newValue || entry.name != draft.normalized().name
    }

    public mutating func remove(_ id: String) throws {
        guard let index = entries.firstIndex(where: { $0.id == id }) else { throw VaultError.notFound }
        entries.remove(at: index)
    }

    /// Opens the value of the record `id`.
    public func value(_ id: String, key: SymmetricKey) throws -> VaultSecret {
        guard let entry = entry(id) else { throw VaultError.notFound }
        return try VaultSeal.open(entry.sealed, id: entry.id, name: entry.name, key: key)
    }
}
