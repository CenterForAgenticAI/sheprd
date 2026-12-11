import CryptoKit
import Foundation
import LocalAuthentication
import Security
import SheprdRemoteCore

/// The key this device signs commits with (`docs/remote-signing-plan.md`,
/// Key type): made in the Secure Enclave, usable only with the face or
/// finger enrolled when it was made, and never this device's pairing key,
/// which signs in the background. The same key answers every computer.
enum SigningKey {
    private static let account = "signing.key"

    enum Failure: Error, LocalizedError, Equatable {
        case cancelled
        /// Another face or finger was enrolled since, which ends the key.
        case invalidated
        case lockedOut
        case unavailable
        case other(String)

        var errorDescription: String? {
            switch self {
            case .cancelled: String(localized: "Cancelled.")
            case .invalidated: String(localized: "\(VaultKeys.biometryName) changed, which ended this signing key. Make a new one in Settings > Commit Signing.")
            case .lockedOut: String(localized: "\(VaultKeys.biometryName) is locked. Unlock with the passcode, then try again.")
            case .unavailable: String(localized: "Signing needs a Secure Enclave with \(VaultKeys.biometryName) set up.")
            case let .other(message): message
            }
        }
    }

    /// The key's public half, read without a prompt; `nil` without a key.
    static func publicKey() throws -> P256.Signing.PublicKey? {
        guard let data = try Keychain.read(account, group: nil) else { return nil }
        return try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: data).publicKey
    }

    static var canMake: Bool { SecureEnclave.isAvailable && VaultKeys.biometry() == .available }

    /// Makes a key in place of any there was.
    static func make() throws -> P256.Signing.PublicKey {
        guard canMake else { throw Failure.unavailable }
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, [.privateKeyUsage, .biometryCurrentSet], nil
        ) else { throw Failure.unavailable }
        let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: access)
        try Keychain.write(key.dataRepresentation, account: account, group: nil)
        return key.publicKey
    }

    static func delete() throws {
        try Keychain.delete(account, group: nil)
    }

    /// Signs `object` for Git behind one biometric prompt, which says
    /// `reason`. There is no passcode fallback. The bytes signed are built
    /// here from the object the person saw.
    static func sign(_ object: SigningObject, reason: String) async throws -> Data {
        let message = SSHSignature.signedData(for: object.bytes)
        return try await Task.detached(priority: .userInitiated) {
            guard let data = try Keychain.read(account, group: nil) else { throw Failure.invalidated }
            let context = LAContext()
            context.localizedFallbackTitle = ""
            do {
                _ = try await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)
            } catch let error as LAError {
                switch error.code {
                case .userCancel, .appCancel, .systemCancel, .userFallback: throw Failure.cancelled
                case .biometryLockout: throw Failure.lockedOut
                case .biometryNotEnrolled, .passcodeNotSet, .biometryNotAvailable: throw Failure.unavailable
                default: throw Failure.other(error.localizedDescription)
                }
            }
            do {
                let key = try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: data, authenticationContext: context)
                return try key.signature(for: message).rawRepresentation
            } catch {
                // The person just proved themselves, so the key itself is gone.
                throw Failure.invalidated
            }
        }.value
    }
}
