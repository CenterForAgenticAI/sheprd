import Foundation
import SheprdRemoteCore

/// The maintainer's signed announcements (`https://sheprd.org/announcements.json`),
/// checked by the Rust verifier shared with desktop, which also picks the one
/// message this phone shows: the newest for iOS and this version that the
/// person has not closed.
public struct Announcement: Decodable, Equatable, Sendable {
    /// One message, as Home's banner shows it.
    public struct Message: Decodable, Equatable, Sendable, Identifiable {
        public enum Level: String, Decodable, Sendable {
            case info, warning, critical
        }

        public struct Link: Decodable, Equatable, Sendable {
            public let label: String
            public let url: String

            public init(label: String, url: String) {
                self.label = label
                self.url = url
            }
        }

        /// What the phone keeps once the message is closed.
        public let id: String
        public let level: Level
        public let title: String
        /// May be empty.
        public let body: String
        public let link: Link?
        /// Unix seconds.
        public let published: UInt64

        public init(id: String, level: Level, title: String, body: String, link: Link?, published: UInt64) {
            self.id = id
            self.level = level
            self.title = title
            self.body = body
            self.link = link
            self.published = published
        }
    }

    /// The file's stamp: the phone keeps the newest so an older file
    /// cannot be replayed.
    public let serial: UInt64
    public let expires: UInt64
    public let message: Message?

    /// What the FFI is asked: the downloaded file and its signatures as
    /// base64url, with what this phone kept and closed.
    struct Request: Encodable, Equatable {
        var call = "current_announcement"
        let file: String
        let openpgp: String?
        let ed25519: String?
        let now: UInt64
        let kept: UInt64?
        var platform = "ios"
        let version: String
        let dismissed: [String]

        // `openpgp`, `ed25519`, and `kept` are sent as `null` when absent.
        func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(call, forKey: .call)
            try container.encode(file, forKey: .file)
            try container.encode(openpgp, forKey: .openpgp)
            try container.encode(ed25519, forKey: .ed25519)
            try container.encode(now, forKey: .now)
            try container.encode(kept, forKey: .kept)
            try container.encode(platform, forKey: .platform)
            try container.encode(version, forKey: .version)
            try container.encode(dismissed, forKey: .dismissed)
        }

        private enum CodingKeys: String, CodingKey {
            case call, file, openpgp, ed25519, now, kept, platform, version, dismissed
        }
    }

    static func request(
        _ file: Data, openpgp: Data?, ed25519: Data?, now: UInt64, memory: AnnouncementMemory, version: String
    ) -> Request {
        Request(file: Base64URL.encode(file), openpgp: openpgp.map(Base64URL.encode),
                ed25519: ed25519.map(Base64URL.encode), now: now, kept: memory.kept,
                version: version, dismissed: memory.dismissed)
    }

    /// Verifies `file` with either signature and answers the message to show.
    public static func current(
        _ file: Data, openpgp: Data?, ed25519: Data?, now: UInt64, memory: AnnouncementMemory, version: String
    ) throws -> Self {
        let request = request(file, openpgp: openpgp, ed25519: ed25519, now: now, memory: memory, version: version)
        return try JSONDecoder().decode(Self.self, from: FleetLogFFI.call(request))
    }
}

/// What the phone keeps between launches about announcements: the newest
/// serial it accepted, and the ids the person closed, oldest first.
public struct AnnouncementMemory: Codable, Equatable, Sendable {
    /// How many closed ids are kept; the oldest go first.
    public static let dismissedCap = 64

    public private(set) var kept: UInt64?
    public private(set) var dismissed: [String]

    public init(kept: UInt64? = nil, dismissed: [String] = []) {
        self.kept = kept
        self.dismissed = Array(dismissed.suffix(Self.dismissedCap))
    }

    /// Keeps `serial` only when it is newer than the one kept.
    public mutating func accept(serial: UInt64) {
        if kept.map({ serial > $0 }) ?? true { kept = serial }
    }

    /// Closes `id`: it becomes the most recent, and the oldest beyond the
    /// cap are forgotten.
    public mutating func dismiss(_ id: String) {
        dismissed.removeAll { $0 == id }
        dismissed.append(id)
        if dismissed.count > Self.dismissedCap { dismissed.removeFirst(dismissed.count - Self.dismissedCap) }
    }

    /// Undoes closing `id`.
    public mutating func undo(_ id: String) {
        dismissed.removeAll { $0 == id }
    }
}
