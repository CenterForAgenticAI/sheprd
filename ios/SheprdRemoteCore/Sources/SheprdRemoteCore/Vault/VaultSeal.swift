import CryptoKit
import Foundation

/// How a vault value is sealed, the same on iOS and Android
/// (`Fixtures/vault/v1.json`): AES-256-GCM under the vault key with a
/// random 12-byte nonce, the record's id and name as associated data, kept
/// as standard base64 of `nonce || ciphertext || tag`. The associated data
/// ties a value to its record, so renaming a record seals it again.
public enum VaultSeal {
    public static let context = "sheprd.vault.value.v1"
    static let nonceLength = 12
    static let tagLength = 16

    /// `context 0x00 id 0x00 name`, in UTF-8.
    public static func associatedData(id: String, name: String) -> Data {
        var data = Data(context.utf8)
        data.append(0)
        data.append(contentsOf: Array(id.utf8))
        data.append(0)
        data.append(contentsOf: Array(name.utf8))
        return data
    }

    /// Seals `value` for the record `id`/`name`. `nonce` is for test
    /// vectors only; leave it out to get a random one.
    public static func seal(
        _ value: VaultSecret, id: String, name: String, key: SymmetricKey, nonce: AES.GCM.Nonce = AES.GCM.Nonce()
    ) throws -> String {
        let box = try AES.GCM.seal(
            Data(value.text.utf8), using: key, nonce: nonce,
            authenticating: associatedData(id: id, name: name)
        )
        guard let combined = box.combined else { throw VaultError.open }
        return combined.base64EncodedString()
    }

    /// The value sealed for `id`/`name`, or `VaultError.open` when it is
    /// not base64, too short, tampered, sealed under another key, or for
    /// another record.
    public static func open(_ sealed: String, id: String, name: String, key: SymmetricKey) throws(VaultError) -> VaultSecret {
        guard let bytes = Data(base64Encoded: sealed), bytes.count >= nonceLength + tagLength,
              let box = try? AES.GCM.SealedBox(combined: bytes),
              let plain = try? AES.GCM.open(box, using: key, authenticating: associatedData(id: id, name: name)),
              let text = String(data: plain, encoding: .utf8)
        else { throw .open }
        return VaultSecret(text)
    }
}

/// The vault file on disk: the JSON `{"version":1,"entries":[...]}`,
/// sealed whole under the device's metadata key, so names and scopes list
/// without a biometric prompt yet are not readable from a copy of the
/// file alone.
public struct VaultFile: Codable, Equatable, Sendable {
    public static let currentVersion = 1
    static let context = Data("sheprd.vault.file.v1".utf8)

    public var version: Int
    public var entries: [VaultEntry]

    public init(entries: [VaultEntry] = []) {
        version = Self.currentVersion
        self.entries = entries
    }

    public init(json: Data) throws(VaultError) {
        guard let file = try? JSONDecoder().decode(VaultFile.self, from: json), file.version == Self.currentVersion else {
            throw .format
        }
        self = file
    }

    public func json() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(self)
    }

    /// `nonce || ciphertext || tag` of the JSON under `metadataKey`.
    public func sealed(metadataKey: SymmetricKey) throws -> Data {
        let box = try AES.GCM.seal(json(), using: metadataKey, authenticating: Self.context)
        guard let combined = box.combined else { throw VaultError.format }
        return combined
    }

    public init(sealed: Data, metadataKey: SymmetricKey) throws(VaultError) {
        guard let box = try? AES.GCM.SealedBox(combined: sealed),
              let json = try? AES.GCM.open(box, using: metadataKey, authenticating: Self.context)
        else { throw .open }
        try self.init(json: json)
    }
}
