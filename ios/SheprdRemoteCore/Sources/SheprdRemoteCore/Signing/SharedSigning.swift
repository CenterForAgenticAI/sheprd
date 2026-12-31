import CryptoKit
import Foundation

/// Whether each commit waits for the person before a computer signs it. The
/// latest choice wins, on every computer.
public struct SigningMode: Codable, Hashable, Sendable {
    public var confirm: Bool
    /// When it was chosen, Unix milliseconds; 0 when it never was.
    public var updatedMs: UInt64

    public init(confirm: Bool = false, updatedMs: UInt64 = 0) {
        self.confirm = confirm
        self.updatedMs = updatedMs
    }

    enum CodingKeys: String, CodingKey {
        case confirm
        case updatedMs = "updated_ms"
    }

    /// The later of two. Of two made at once, the one that asks.
    public func latest(_ other: SigningMode) -> SigningMode {
        if updatedMs != other.updatedMs { return updatedMs > other.updatedMs ? self : other }
        return confirm ? self : other
    }
}

/// The key every computer signs its agents' commits with, as one computer
/// tells it (`control/signing.rs`, `Shared`).
public struct SharedSigning: Codable, Hashable, Sendable {
    /// `ssh-ed25519 AAAA… comment`; `nil` when there is none.
    public var `public`: String?
    /// That computer has the private half, so it signs.
    public var holds: Bool
    public var mode: SigningMode

    public init(public: String? = nil, holds: Bool = false, mode: SigningMode = SigningMode()) {
        self.public = `public`
        self.holds = holds
        self.mode = mode
    }

    /// `SHA256:…` of a public key line, as GitHub lists it.
    public static func fingerprint(_ line: String) -> String? {
        let parts = line.split(separator: " ")
        guard parts.count >= 2, let blob = Data(base64Encoded: String(parts[1])) else { return nil }
        let digest = Data(SHA256.hash(data: blob)).base64EncodedString()
        return "SHA256:" + digest.trimmingCharacters(in: ["="])
    }
}
