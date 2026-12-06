import CryptoKit
import Foundation

/// Who a push relay handle is made for. Each pairing gets handles of its
/// own: a computer revokes the handles it holds when it drops this phone
/// (unpairing, idle expiry, a re-pairing replacing it), and the push relay
/// revokes by handle, so a handle two pairings shared would stop working
/// for both.
public enum PushRelayHolder: Hashable, Sendable {
    /// The pairing with the computer of CA `fingerprint` that gave this
    /// phone device id `device`. A new pairing with the same computer is a
    /// new holder, so dropping the old record revokes none of its handles.
    case pairing(fingerprint: Fingerprint, device: String)
    /// This phone's own pushes to the push relay: self tests and shared
    /// Live Activity binds, which no computer holds.
    case thisPhone

    /// How it is named in a handle's key and kept beside it.
    public var name: String {
        switch self {
        case let .pairing(fingerprint, device): "pairing:\(fingerprint.hex)/\(device)"
        case .thisPhone: "this-phone"
        }
    }
}

/// The push relay handles this phone made and may hand out again while
/// their token and credential last, kept so they can be revoked later.
/// Encoded as the array of handles the app always kept.
public struct PushRelayHandles: Codable, Equatable, Sendable {
    public struct Made: Codable, Equatable, Sendable {
        /// A hash of the kind, token, credential, holder, and scope, so the
        /// token itself is not kept beside its handle.
        public let key: String
        public let handle: String
        public let group: String?
        /// `PushRelayHolder.name`; `nil` for one made before handles were
        /// made per pairing, which no lookup finds again.
        public let holder: String?
        /// When the credential it carries expires, after which the push
        /// relay refuses it and it needs no revoking.
        public let expires: Date

        public init(key: String, handle: String, group: String?, holder: String?, expires: Date) {
            self.key = key
            self.handle = handle
            self.group = group
            self.holder = holder
            self.expires = expires
        }
    }

    /// More than one phone holds at once: per pairing, an alert, a
    /// push-to-start, and a shared card's handle, and its activities'.
    public static let capacity = 128

    /// Newest last, at most `capacity`.
    public private(set) var made: [Made]

    public init(_ made: [Made] = []) {
        self.made = made
    }

    public init(from decoder: any Decoder) throws {
        made = try decoder.singleValueContainer().decode([Made].self)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(made)
    }

    /// The key a handle of `kind` for `token`, `credential`, `holder`, and
    /// an optional shared card `group` and `slot` is found by.
    public static func key(
        kind: PushRelayKind, token: String, credential: String,
        holder: PushRelayHolder, group: String? = nil, slot: String? = nil
    ) -> String {
        let scope = group.map { "|" + $0 + "|" + (slot ?? "") } ?? ""
        let text = "\(kind.rawValue)|\(token.lowercased())|\(credential)|\(holder.name)\(scope)"
        return Base64URL.encode(Data(SHA256.hash(data: Data(text.utf8))))
    }

    /// The handle made before under `key`, if it is still kept.
    public func handle(forKey key: String) -> String? {
        made.first { $0.key == key }?.handle
    }

    /// Keeps `new`, drops handles whose credential ran out by `now`, and
    /// answers the still-good ones evicted past `capacity`, which the
    /// caller revokes: one forgotten while it works could not be later.
    public mutating func add(_ new: Made, now: Date) -> [String] {
        made.append(new)
        made.removeAll { $0.expires <= now }
        let evicted = made.prefix(max(0, made.count - Self.capacity)).map(\.handle)
        made.removeFirst(evicted.count)
        return evicted
    }

    /// Forgets `handle`, which the push relay answered `gone` for, so the
    /// next lookup makes a new one. Answers it while its credential is
    /// still good at `now`, for the caller to revoke: `gone` may be APNs's
    /// word on the token rather than a revocation, and once forgotten the
    /// handle could not be revoked later.
    public mutating func forget(handle: String, now: Date) -> [String] {
        forget(now: now) { $0.handle == handle }
    }

    /// Forgets every handle made for `holder`, so the next registration
    /// with it sends new ones. Answers the still-good ones, to revoke.
    public mutating func forget(holder: PushRelayHolder, now: Date) -> [String] {
        forget(now: now) { $0.holder == holder.name }
    }

    private mutating func forget(now: Date, where matches: (Made) -> Bool) -> [String] {
        let gone = made.filter(matches)
        made.removeAll(where: matches)
        return gone.filter { $0.expires > now }.map(\.handle)
    }

    /// Drops handles whose credential ran out by `now`.
    public mutating func dropExpired(now: Date) {
        made.removeAll { $0.expires <= now }
    }

    /// The handles still good at `now`, optionally only `group`'s.
    public func live(at now: Date, group: String? = nil) -> [String] {
        made.filter { $0.expires > now && (group == nil || $0.group == group) }.map(\.handle)
    }
}
