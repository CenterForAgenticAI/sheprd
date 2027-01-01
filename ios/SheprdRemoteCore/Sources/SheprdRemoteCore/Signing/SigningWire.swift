import CryptoKit
import Foundation

/// A commit or tag waiting on a computer for this device's signature
/// (`crates/sheprd-remote-control/src/control/signing.rs`). Only `object`
/// is signed; everything else is what the computer says.
public struct SigningRequest: Codable, Hashable, Sendable, Identifiable {
    public struct GitObject: Codable, Hashable, Sendable {
        public var kind: String
        public var data: String

        public init(kind: String, data: String) {
            self.kind = kind
            self.data = data
        }
    }

    public var id: String
    public var object: String
    public var computer: String
    public var folder: String
    public var repository: String?
    public var branch: String?
    public var chat: String?
    public var pane: String?
    public var remainingMs: UInt64
    /// Silence stops the commit, where it otherwise leaves it unsigned.
    public var required: Bool?
    public var proof: [GitObject]

    public init(
        id: String, object: String, computer: String, folder: String, repository: String? = nil, branch: String? = nil,
        chat: String? = nil, pane: String? = nil, remainingMs: UInt64, required: Bool? = nil, proof: [GitObject]
    ) {
        self.id = id
        self.object = object
        self.computer = computer
        self.folder = folder
        self.repository = repository
        self.branch = branch
        self.chat = chat
        self.pane = pane
        self.remainingMs = remainingMs
        self.required = required
        self.proof = proof
    }

    enum CodingKeys: String, CodingKey {
        case id, object, computer, folder, repository, branch, chat, pane, required, proof
        case remainingMs = "remaining_ms"
    }
}

public struct SigningRequests: Codable, Hashable, Sendable {
    /// The key this computer has for this device, if any.
    public var key: String?
    public var requests: [SigningRequest]
}

public enum SigningDecision: Codable, Hashable, Sendable {
    case deny
    case sign(Data)

    private enum CodingKeys: String, CodingKey { case decision, signature }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        switch try c.decode(String.self, forKey: .decision) {
        case "deny": self = .deny
        case "sign":
            guard let raw = Base64URL.decode(try c.decode(String.self, forKey: .signature)) else {
                throw DecodingError.dataCorruptedError(forKey: .signature, in: c, debugDescription: "not base64url")
            }
            self = .sign(raw)
        default: throw DecodingError.dataCorruptedError(forKey: .decision, in: c, debugDescription: "unknown decision")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .deny: try c.encode("deny", forKey: .decision)
        case let .sign(raw):
            try c.encode("sign", forKey: .decision)
            try c.encode(Base64URL.encode(raw), forKey: .signature)
        }
    }
}

public struct SigningDecided: Codable, Hashable, Sendable {
    public enum Outcome: String, Codable, Hashable, Sendable {
        case denied, gone, signed, unverified
    }

    public var outcome: Outcome
}

public struct SigningEnrollment: Codable, Hashable, Sendable {
    public var key: String
    public init(key: String) { self.key = key }
}

public struct SigningEnrolled: Codable, Hashable, Sendable {
    public var enrolled: Bool
}

/// OpenSSH's signature format (`PROTOCOL.sshsig`) for a P-256 key.
public enum SSHSignature {
    /// What is signed to sign `object` for Git: its hash under Git's own
    /// namespace, so the signature is good for nothing else.
    public static func signedData(for object: Data) -> Data {
        var data = Data("SSHSIG".utf8)
        append(Data("git".utf8), to: &data)
        append(Data(), to: &data)
        append(Data("sha512".utf8), to: &data)
        append(Data(SHA512.hash(data: object)), to: &data)
        return data
    }

    /// `ecdsa-sha2-nistp256 AAAA…`, as GitHub takes it.
    public static func publicKey(_ key: P256.Signing.PublicKey) -> String {
        "ecdsa-sha2-nistp256 \(blob(key).base64EncodedString())"
    }

    /// `SHA256:…`, as GitHub lists the key.
    public static func fingerprint(_ key: P256.Signing.PublicKey) -> String {
        let digest = Data(SHA256.hash(data: blob(key))).base64EncodedString()
        return "SHA256:" + digest.trimmingCharacters(in: ["="])
    }

    private static func blob(_ key: P256.Signing.PublicKey) -> Data {
        var blob = Data()
        append(Data("ecdsa-sha2-nistp256".utf8), to: &blob)
        append(Data("nistp256".utf8), to: &blob)
        append(key.x963Representation, to: &blob)
        return blob
    }

    private static func append(_ bytes: Data, to data: inout Data) {
        withUnsafeBytes(of: UInt32(bytes.count).bigEndian) { data.append(contentsOf: $0) }
        data.append(bytes)
    }
}
