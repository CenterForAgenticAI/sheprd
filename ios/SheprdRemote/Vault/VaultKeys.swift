import CryptoKit
import Foundation
import LocalAuthentication
import Security
import SheprdRemoteCore

/// The vault's two keys (`docs/mobile-secret-vault-plan.md`, Decisions).
///
/// - The vault key seals each value. It is a Keychain item of this app
///   alone, readable only with the phone's passcode set and the biometric
///   enrolled when it was made (`.biometryCurrentSet`): there is no passcode
///   fallback, and enrolling another face or finger makes it unreadable.
/// - The metadata key seals the vault file, so names and scopes list
///   without a prompt. It is an ordinary item of this app, readable after
///   the first unlock and never synced.
enum VaultKeys {
    private static let vaultAccount = "vault.key"
    private static let metadataAccount = "vault.metadata-key"

    enum Biometry: Equatable {
        case available
        case notEnrolled
        case passcodeNotSet
        case unavailable
    }

    enum Failure: Error, LocalizedError, Equatable {
        case cancelled
        case notEnrolled
        case passcodeNotSet
        case lockedOut
        /// The vault key is gone or unreadable: the biometric enrollment
        /// changed, so every sealed value is lost.
        case invalidated
        case accessControl
        case authentication(String)
        case keychain(OSStatus)

        var errorDescription: String? {
            switch self {
            case .cancelled: String(localized: "Cancelled.")
            case .notEnrolled: String(localized: "Set up \(VaultKeys.biometryName) to use the vault.")
            case .passcodeNotSet: String(localized: "Set a passcode and \(VaultKeys.biometryName) to use the vault.")
            case .lockedOut: String(localized: "\(VaultKeys.biometryName) is locked. Unlock the phone with its passcode, then try again.")
            case .invalidated: String(localized: "The vault key changed, so its values cannot be opened.")
            case .accessControl: String(localized: "Could not set up the vault key's access control.")
            case let .authentication(message): message
            case let .keychain(status):
                String(localized: "Keychain: \(SecCopyErrorMessageString(status, nil) as String? ?? "error \(status)")")
            }
        }
    }

    /// Face ID, Touch ID, or Optic ID, as this device has.
    static var biometryName: String {
        let context = LAContext()
        _ = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        switch context.biometryType {
        case .touchID: return "Touch ID"
        case .opticID: return "Optic ID"
        default: return "Face ID"
        }
    }

    static func biometry() -> Biometry {
        var error: NSError?
        if LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error) { return .available }
        switch error.flatMap({ LAError.Code(rawValue: $0.code) }) {
        case .biometryNotEnrolled: return .notEnrolled
        case .passcodeNotSet: return .passcodeNotSet
        // Locked out after failed tries: the key is still there.
        case .biometryLockout: return .available
        default: return .unavailable
        }
    }

    // MARK: Metadata key

    /// The metadata key, made the first time the vault is written.
    static func metadataKey(create: Bool) throws -> SymmetricKey? {
        if let data = try Keychain.read(metadataAccount, group: nil) { return SymmetricKey(data: data) }
        guard create else { return nil }
        let key = SymmetricKey(size: .bits256)
        try Keychain.write(key.withUnsafeBytes { Data($0) }, account: metadataAccount, group: nil)
        return key
    }

    // MARK: Vault key

    private static func vaultQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Keychain.service,
            kSecAttrAccount as String: vaultAccount,
        ]
    }

    /// Whether a vault key exists, asked without a prompt.
    static func hasVaultKey() throws -> Bool {
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = vaultQuery()
        query[kSecUseAuthenticationContext as String] = context
        query[kSecReturnAttributes as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        switch status {
        case errSecSuccess, errSecInteractionNotAllowed: return true
        case errSecItemNotFound: return false
        default: throw Failure.keychain(status)
        }
    }

    /// The vault key, behind one biometric prompt: everything one user
    /// action needs reads under this one evaluated context. `create` makes
    /// a key when none can be read, which only an empty vault may do.
    static func vaultKey(reason: String, create: Bool) async throws -> SymmetricKey {
        // Bytes cross back from the task, which every SDK sees as Sendable.
        let data = try await Task.detached(priority: .userInitiated) {
            let context = LAContext()
            // No "Enter Password" button: the vault opens by biometric only.
            context.localizedFallbackTitle = ""
            do {
                _ = try await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)
            } catch let error as LAError {
                throw VaultKeys.failure(error)
            }
            return try VaultKeys.readVaultKey(context, create: create)
        }.value
        return SymmetricKey(data: data)
    }

    private static func failure(_ error: LAError) -> Failure {
        switch error.code {
        case .userCancel, .appCancel, .systemCancel, .userFallback: .cancelled
        case .biometryNotEnrolled: .notEnrolled
        case .passcodeNotSet: .passcodeNotSet
        case .biometryLockout: .lockedOut
        default: .authentication(error.localizedDescription)
        }
    }

    private static func readVaultKey(_ context: LAContext, create: Bool) throws -> Data {
        var query = vaultQuery()
        query[kSecUseAuthenticationContext as String] = context
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess:
            guard let data = result as? Data, data.count == 32 else { throw Failure.invalidated }
            return data
        case errSecUserCanceled:
            throw Failure.cancelled
        case errSecItemNotFound, errSecAuthFailed:
            // An item made under another enrollment no longer opens.
            guard create else { throw Failure.invalidated }
            try deleteVaultKey()
            return try makeVaultKey()
        default:
            throw Failure.keychain(status)
        }
    }

    private static func makeVaultKey() throws -> Data {
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .biometryCurrentSet, nil
        ) else { throw Failure.accessControl }
        let key = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
        var query = vaultQuery()
        query[kSecValueData as String] = key
        query[kSecAttrAccessControl as String] = access
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else { throw Failure.keychain(status) }
        return key
    }

    static func deleteVaultKey() throws {
        let status = SecItemDelete(vaultQuery() as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure.keychain(status) }
    }
}

/// The vault file: one file in the app's own Application Support, sealed
/// under the metadata key, excluded from backups, and written atomically.
enum VaultDisk {
    static var folder: URL { URL.applicationSupportDirectory.appending(path: "Vault", directoryHint: .isDirectory) }
    static var file: URL { folder.appending(path: "vault.v1.bin") }

    static func load() throws -> VaultFile {
        guard FileManager.default.fileExists(atPath: file.path(percentEncoded: false)) else { return VaultFile() }
        // A file whose key is gone cannot be read; Reset starts over.
        guard let key = try VaultKeys.metadataKey(create: false) else { throw VaultError.open }
        return try VaultFile(sealed: Data(contentsOf: file), metadataKey: key)
    }

    static func save(_ vault: VaultFile) throws {
        guard let key = try VaultKeys.metadataKey(create: true) else { throw VaultError.open }
        try FileManager.default.createDirectory(
            at: folder, withIntermediateDirectories: true,
            attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        )
        try excludeFromBackup(folder)
        try vault.sealed(metadataKey: key).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        try excludeFromBackup(file)
    }

    /// Deletes the file and the vault key. The metadata key stays; it
    /// protects nothing on its own.
    static func erase() throws {
        if FileManager.default.fileExists(atPath: folder.path(percentEncoded: false)) {
            try FileManager.default.removeItem(at: folder)
        }
        try VaultKeys.deleteVaultKey()
    }

    private static func excludeFromBackup(_ url: URL) throws {
        var url = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try url.setResourceValues(values)
    }
}
