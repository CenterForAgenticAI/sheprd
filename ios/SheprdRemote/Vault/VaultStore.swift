import CryptoKit
import Foundation
import SheprdRemoteCore

/// The vault as Settings > Vault shows it: the records' metadata, read
/// without a prompt, and the actions that need the vault key, each behind
/// exactly one biometric prompt. Values are opened only for the action that
/// needs them and never kept here.
@MainActor
@Observable
final class VaultStore {
    enum Phase: Equatable {
        case loading
        case ready
        /// The file or its key cannot be read; only Reset helps.
        case unreadable(String)
        /// The vault key no longer opens, after a biometric enrollment
        /// change: the values are lost, and these are the names they had.
        case invalidated([String])
    }

    private(set) var phase = Phase.loading
    private(set) var vault = VaultFile()
    private(set) var biometry = VaultKeys.Biometry.available

    var entries: [VaultEntry] {
        vault.entries.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    func load() async {
        refreshBiometry()
        let result = await Task.detached(priority: .userInitiated) { () -> Result<(VaultFile, Bool), Error> in
            Result { (try VaultDisk.load(), try VaultKeys.hasVaultKey()) }
        }.value
        switch result {
        case let .success((vault, hasKey)):
            self.vault = vault
            // Values without the key that sealed them: the enrollment
            // changed and the Keychain dropped the key.
            phase = !hasKey && !vault.entries.isEmpty ? .invalidated(vault.entries.map(\.name)) : .ready
        case let .failure(error):
            phase = .unreadable(error.localizedDescription)
        }
    }

    func refreshBiometry() {
        biometry = VaultKeys.biometry()
    }

    /// Adds (`id` nil) or changes a record. Checks everything first, so a
    /// refused edit says why before any prompt; asks for the biometric only
    /// when a value is sealed (a new value, or a rename).
    func save(_ id: String?, draft: VaultDraft, value: VaultSecret?) async throws {
        try vault.check(id, draft: draft, value: value)
        var key: SymmetricKey?
        if vault.needsKey(id, draft: draft, newValue: value != nil) {
            let reason = id == nil
                ? String(localized: "Add \(draft.normalized().name) to the vault")
                : String(localized: "Save \(draft.normalized().name)")
            key = try await unlock(reason: reason, create: vault.entries.isEmpty)
        }
        // Read again after the prompt: the vault is the one on screen now.
        var next = vault
        if let id {
            try next.update(id, to: draft, value: value, key: key)
        } else if let value, let key {
            try next.add(draft, value: value, key: key)
        }
        try await write(next)
    }

    func delete(_ id: String) async throws {
        var next = vault
        try next.remove(id)
        try await write(next)
    }

    /// Opens one value for showing; the caller hides it again.
    func reveal(_ id: String) async throws -> VaultSecret {
        guard let entry = vault.entry(id) else { throw VaultError.notFound }
        let key = try await unlock(reason: String(localized: "Show \(entry.name)"), create: false)
        return try vault.value(id, key: key)
    }

    /// Deletes the vault file and its key, after an enrollment change or a
    /// file that cannot be read.
    func reset() async throws {
        try await Task.detached(priority: .userInitiated) { try VaultDisk.erase() }.value
        vault = VaultFile()
        phase = .ready
    }

    private func unlock(reason: String, create: Bool) async throws -> SymmetricKey {
        VaultShield.shared.prompting = true
        defer { VaultShield.shared.prompting = false }
        do {
            return try await VaultKeys.vaultKey(reason: reason, create: create)
        } catch VaultKeys.Failure.invalidated {
            phase = .invalidated(vault.entries.map(\.name))
            throw VaultKeys.Failure.invalidated
        } catch let failure as VaultKeys.Failure where failure == .notEnrolled || failure == .passcodeNotSet {
            refreshBiometry()
            throw failure
        }
    }

    private func write(_ next: VaultFile) async throws {
        try await Task.detached(priority: .userInitiated) { try VaultDisk.save(next) }.value
        vault = next
    }
}
