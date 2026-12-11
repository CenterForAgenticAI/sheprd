import Foundation
import SheprdRemoteCore

/// The maintainer's signed announcements (`https://sheprd.org/announcements.json`),
/// checked by the Rust verifier shared with desktop, which also picks the one
/// message this phone shows: the newest for iOS and this version that comes
/// after the newest one the person closed.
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
        /// When it stops showing, in Unix seconds: its own expiry or the
        /// file's, whichever is first.
        public let expires: UInt64

        public init(
            id: String, level: Level, title: String, body: String, link: Link?, published: UInt64,
            expires: UInt64 = .max
        ) {
            self.id = id
            self.level = level
            self.title = title
            self.body = body
            self.link = link
            self.published = published
            self.expires = expires
        }

        /// Its place in the order messages show in, kept once it is closed.
        public var place: AnnouncementMemory.Closed {
            AnnouncementMemory.Closed(published: published, id: id)
        }

        /// Whether it has stopped showing at `now`.
        public func expired(at now: Date) -> Bool {
            now.timeIntervalSince1970 >= Double(expires)
        }
    }

    /// The file's stamp: the phone keeps the newest so an older file
    /// cannot be replayed.
    public let serial: UInt64
    public let expires: UInt64
    public let message: Message?

    /// What the FFI is asked: the downloaded file and its signatures as
    /// base64url, with the serial this phone kept and the place it closed.
    struct Request: Encodable, Equatable {
        var call = "current_announcement"
        let file: String
        let openpgp: String?
        let ed25519: String?
        let now: UInt64
        let kept: UInt64?
        var platform = "ios"
        let version: String
        let closed: AnnouncementMemory.Closed?

        // `openpgp`, `ed25519`, `kept`, and `closed` are sent as `null` when absent.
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
            try container.encode(closed, forKey: .closed)
        }

        private enum CodingKeys: String, CodingKey {
            case call, file, openpgp, ed25519, now, kept, platform, version, closed
        }
    }

    static func request(
        _ file: Data, openpgp: Data?, ed25519: Data?, now: UInt64, memory: AnnouncementMemory, version: String
    ) -> Request {
        Request(file: Base64URL.encode(file), openpgp: openpgp.map(Base64URL.encode),
                ed25519: ed25519.map(Base64URL.encode), now: now, kept: memory.kept,
                version: version, closed: memory.closed)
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
/// serial it accepted, and the place of the newest message the person
/// closed, so neither it nor an older one shows again, even once it expires
/// or leaves the file.
public struct AnnouncementMemory: Codable, Equatable, Sendable {
    /// A message's place in the order messages show in: `published`, then
    /// `id`, as `sheprd_announcements::Closed` compares them.
    public struct Closed: Codable, Comparable, Sendable {
        public let published: UInt64
        public let id: String

        public init(published: UInt64, id: String) {
            self.published = published
            self.id = id
        }

        public static func < (lhs: Self, rhs: Self) -> Bool {
            (lhs.published, lhs.id) < (rhs.published, rhs.id)
        }
    }

    public private(set) var kept: UInt64?
    public private(set) var closed: Closed?

    public init(kept: UInt64? = nil, closed: Closed? = nil) {
        self.kept = kept
        self.closed = closed
    }

    /// Keeps `serial` only when it is newer than the one kept.
    public mutating func accept(serial: UInt64) {
        if kept.map({ serial > $0 }) ?? true { kept = serial }
    }

    /// Closes `message`, keeping the newer of its place and the one kept.
    public mutating func close(_ message: Announcement.Message) {
        let place = message.place
        if closed.map({ place > $0 }) ?? true { closed = place }
    }

    /// Puts back `place`, what was closed before an Undo'd close.
    public mutating func restore(_ place: Closed?) {
        closed = place
    }

    /// Whether `message` is the closed one or older.
    public func hides(_ message: Announcement.Message) -> Bool {
        closed.map { message.place <= $0 } ?? false
    }
}
