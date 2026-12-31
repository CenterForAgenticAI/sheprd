import CryptoKit
import Foundation

/// What a computer does with a commit an agent makes.
public enum SigningApproval: Hashable, Sendable {
    /// Signs it at once.
    case atOnce
    /// Waits for the person.
    case ask
}

/// On the wire it is whether to confirm.
extension SigningApproval: Codable {
    public init(from decoder: any Decoder) throws {
        self = try decoder.singleValueContainer().decode(Bool.self) ? .ask : .atOnce
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(self == .ask)
    }
}

/// The person's choice, and when they made it. The latest wins, on every
/// computer.
public struct SigningMode: Codable, Hashable, Sendable {
    public var approval: SigningApproval
    /// When it was chosen, Unix milliseconds; 0 when it never was.
    public var updatedMs: UInt64

    public init(_ approval: SigningApproval = .atOnce, updatedMs: UInt64 = 0) {
        self.approval = approval
        self.updatedMs = updatedMs
    }

    enum CodingKeys: String, CodingKey {
        case approval = "confirm"
        case updatedMs = "updated_ms"
    }

    /// The later of two. Of two made at once, the one that asks.
    public func latest(_ other: SigningMode) -> SigningMode {
        if updatedMs != other.updatedMs { return updatedMs > other.updatedMs ? self : other }
        return approval == .ask ? self : other
    }

    /// A choice from the future counts as made at `now`, so later ones win.
    func made(by now: UInt64) -> SigningMode {
        SigningMode(approval, updatedMs: min(updatedMs, now))
    }
}

/// Has every computer forget `key`, a public key line.
public struct SharedSigningRemoval: Codable, Sendable {
    public var key: String

    public init(key: String) { self.key = key }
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

    /// Whether `line` is one Ed25519 public key and nothing else, so what is
    /// copied to GitHub is what its fingerprint names.
    static func isKey(_ line: String) -> Bool {
        let parts = line.split(separator: " ", maxSplits: 2, omittingEmptySubsequences: false)
        guard line.unicodeScalars.allSatisfy({ (" " ... "~").contains($0) }),
              parts.count >= 2, parts[0] == "ssh-ed25519",
              let blob = Data(base64Encoded: String(parts[1])), blob.base64EncodedString() == parts[1]
        else { return false }
        let head = Data([0, 0, 0, 11]) + Data("ssh-ed25519".utf8) + Data([0, 0, 0, 32])
        return blob.count == head.count + 32 && blob.starts(with: head)
    }

    /// `SHA256:…` of a public key line, as GitHub lists it.
    public static func fingerprint(_ line: String) -> String? {
        let parts = line.split(separator: " ")
        guard parts.count >= 2, let blob = Data(base64Encoded: String(parts[1])) else { return nil }
        let digest = Data(SHA256.hash(data: blob)).base64EncodedString()
        return "SHA256:" + digest.trimmingCharacters(in: ["="])
    }
}
